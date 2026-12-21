package dev.materiallinux.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import dev.materiallinux.app.ui.MaterialLinuxApp
import dev.materiallinux.app.ui.theme.MaterialLinuxTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            MaterialLinuxTheme {
                MaterialLinuxApp()
            }
        }
    }
}
