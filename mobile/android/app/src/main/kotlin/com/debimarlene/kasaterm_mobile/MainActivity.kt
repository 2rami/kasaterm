package com.debimarlene.kasaterm_mobile

import android.content.ComponentName
import android.content.pm.PackageManager
import android.os.Build
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel

class MainActivity : FlutterActivity() {
    private val variants = listOf(
        "original", "dark", "night", "rain", "rain_night", "snow", "sakura",
        "sunset", "raincoat", "winter", "summer", "hoodie", "pajama", "monochrome", "accent"
    )

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "kasaterm/app_icon")
            .setMethodCallHandler { call, result ->
                val key = call.arguments as? String
                if (call.method != "set") {
                    result.notImplemented()
                } else if (key == null || key !in variants) {
                    result.error("invalid_icon", "Unknown app icon", null)
                } else {
                    try {
                        setLauncherIcon(key)
                        result.success(null)
                    } catch (error: Exception) {
                        result.error("icon_failed", error.localizedMessage, null)
                    }
                }
            }
    }

    private fun component(key: String) = ComponentName(packageName, "${MainActivity::class.java.name.substringBeforeLast('.')}.Icon_$key")

    private fun isEnabled(key: String): Boolean = when (packageManager.getComponentEnabledSetting(component(key))) {
        PackageManager.COMPONENT_ENABLED_STATE_DEFAULT -> key == "original"
        PackageManager.COMPONENT_ENABLED_STATE_ENABLED -> true
        else -> false
    }

    private fun setLauncherIcon(key: String) {
        val changed = (listOf(key) + variants.filter { it != key }).filter { isEnabled(it) != (it == key) }
        if (changed.isEmpty()) return
        val flags = PackageManager.DONT_KILL_APP
        if (Build.VERSION.SDK_INT >= 33) {
            packageManager.setComponentEnabledSettings(changed.map {
                PackageManager.ComponentEnabledSetting(component(it),
                    if (it == key) PackageManager.COMPONENT_ENABLED_STATE_ENABLED else PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                    flags)
            })
        } else {
            // Enable the new alias first so an interruption cannot leave the app without a launcher entry.
            for (variant in changed) {
                packageManager.setComponentEnabledSetting(component(variant),
                    if (variant == key) PackageManager.COMPONENT_ENABLED_STATE_ENABLED else PackageManager.COMPONENT_ENABLED_STATE_DISABLED,
                    flags)
            }
        }
    }
}
