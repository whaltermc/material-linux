use serde::Serialize;

/// One downloadable root filesystem archive.
#[derive(Debug, Clone, Serialize)]
pub struct Artifact {
    /// HTTPS URL of the archive.
    pub url: &'static str,
    /// File name used in the local cache.
    pub file_name: &'static str,
    /// Pinned SHA-256. The archive is rejected when its hash differs.
    pub sha256: &'static str,
    /// Exact size in bytes.
    pub size_bytes: u64,
    /// Container format of the archive.
    pub format: &'static str,
}

/// A supported Linux distribution.
#[derive(Debug, Clone, Serialize)]
pub struct DistributionSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub release: &'static str,
    pub version: &'static str,
    pub architecture: &'static str,
    pub artifact: Artifact,
    /// Shell started for a shell session.
    pub default_shell: &'static str,
    /// Command that updates packages inside the guest.
    pub update_command: &'static [&'static str],
    /// Extra space the installation needs beyond the archive itself
    /// (extracted files plus package caches).
    pub extra_space_bytes: u64,
}

impl DistributionSpec {
    /// Free space needed before an install starts.
    pub fn required_space_bytes(&self) -> u64 {
        self.artifact.size_bytes + self.extra_space_bytes
    }
}

/// Pinned catalog.
///
/// Every checksum and size below was checked by downloading the archive and
/// hashing it (2026-12-21). To update a distribution, change the URL, size and
/// checksum together. A URL must point to an immutable artifact: the Arch
/// archive uses its dated release path and Debian uses a pinned artifact
/// commit, so a new upstream release never changes the bytes behind a pin.
pub const CATALOG: &[DistributionSpec] = &[
    DistributionSpec {
        id: "arch",
        name: "Arch Linux ARM",
        summary: "Rolling release. Large download, includes pacman and the base system.",
        release: "2026.08",
        version: "rolling (aarch64)",
        architecture: "aarch64",
        artifact: Artifact {
            url: "https://ca.us.mirror.archlinuxarm.org/os/multi/ArchLinuxARM-2026.08-aarch64-rootfs.tar.gz",
            file_name: "ArchLinuxARM-2026.08-aarch64-rootfs.tar.gz",
            sha256: "42a4eeaa038994ffd31fa173256ef2f0ef511358eeb41b9ea1f8626391b9b319",
            size_bytes: 829_367_415,
            format: "tar.gz",
        },
        default_shell: "/bin/bash",
        update_command: &["pacman", "-Syu", "--noconfirm"],
        extra_space_bytes: 2_200_000_000,
    },
    DistributionSpec {
        id: "debian",
        name: "Debian GNU/Linux",
        summary: "Stable Debian trixie, slim container root filesystem (about 30 MB).",
        release: "trixie (13) slim",
        version: "20261005",
        architecture: "arm64",
        artifact: Artifact {
            url: "https://raw.githubusercontent.com/debuerreotype/docker-debian-artifacts/cf1f4a45447842b45e9952e0f018ae734a7341c7/trixie/slim/oci/blobs/rootfs.tar.gz",
            file_name: "debian-trixie-slim-arm64-rootfs.tar.gz",
            sha256: "bbeda6b4abb749f743f4547ef5a28070a14de8caef211daa5afb78d5b5fa21ba",
            size_bytes: 30_200_282,
            format: "tar.gz",
        },
        default_shell: "/bin/sh",
        update_command: &[
            "/bin/sh",
            "-c",
            "apt-get update && DEBIAN_FRONTEND=noninteractive apt-get -y upgrade",
        ],
        extra_space_bytes: 150_000_000,
    },
    DistributionSpec {
        id: "ubuntu",
        name: "Ubuntu Base",
        summary: "Ubuntu 24.04 LTS minimal base root filesystem (about 30 MB).",
        release: "24.04.5 LTS (noble)",
        version: "24.04.5",
        architecture: "arm64",
        artifact: Artifact {
            url: "https://cdimage.ubuntu.com/ubuntu-base/releases/noble/release/ubuntu-base-24.04.5-base-arm64.tar.gz",
            file_name: "ubuntu-base-24.04.5-base-arm64.tar.gz",
            sha256: "a91d5a93010193712d346d761372b7c9db6dfcf093893161c64ca107f05914f2",
            size_bytes: 29_936_675,
            format: "tar.gz",
        },
        default_shell: "/bin/bash",
        update_command: &[
            "/bin/sh",
            "-c",
            "apt-get update && DEBIAN_FRONTEND=noninteractive apt-get -y upgrade",
        ],
        extra_space_bytes: 150_000_000,
    },
];

/// All supported distributions.
pub fn catalog() -> &'static [DistributionSpec] {
    CATALOG
}

/// Find a distribution by id (`arch`, `debian`, `ubuntu`).
pub fn find(id: &str) -> Option<&'static DistributionSpec> {
    CATALOG.iter().find(|d| d.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_entries_are_complete() {
        assert_eq!(catalog().len(), 3);
        for spec in catalog() {
            assert!(spec.artifact.url.starts_with("https://"), "{}", spec.id);
            assert_eq!(spec.artifact.sha256.len(), 64, "{}", spec.id);
            assert!(spec.artifact.sha256.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(spec.artifact.size_bytes > 1_000_000, "{}", spec.id);
            assert!(spec.update_command.len() >= 1);
            assert!(spec.default_shell.starts_with('/'));
        }
        assert!(find("arch").is_some());
        assert!(find("debian").is_some());
        assert!(find("ubuntu").is_some());
        assert!(find("gentoo").is_none());
    }
}
