package com.rustle.explorer

import android.Manifest
import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.Settings
import android.view.WindowInsets
import android.widget.Toast
import androidx.core.content.FileProvider
import java.io.File

/**
 * Brücke zwischen Rust/Slint und Android. Alle Methoden werden per JNI
 * als statische Methoden aufgerufen (siehe rust/src/platform.rs).
 */
object AndroidBridge {

    private const val REQ_STORAGE = 1001
    private var activityRef: Activity? = null

    @Volatile
    private var topInsetDp: Float = 0f

    @Volatile
    private var bottomInsetDp: Float = 0f

    fun attach(activity: Activity) {
        activityRef = activity

        val density = activity.resources.displayMetrics.density
        fun dimen(name: String): Float {
            val id = activity.resources.getIdentifier(name, "dimen", "android")
            return if (id > 0) {
                activity.resources.getDimensionPixelSize(id).toFloat() / density
            } else {
                0f
            }
        }
        // Fallback, falls der Insets-Listener (noch) nicht gefeuert hat.
        topInsetDp = dimen("status_bar_height")
        bottomInsetDp = dimen("navigation_bar_height")

        val decor = activity.window.decorView
        decor.setOnApplyWindowInsetsListener { view, insets ->
            val (topPx, bottomPx) = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                val bars = insets.getInsets(
                    WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout()
                )
                bars.top to bars.bottom
            } else {
                @Suppress("DEPRECATION")
                insets.systemWindowInsetTop to insets.systemWindowInsetBottom
            }
            topInsetDp = topPx / density
            bottomInsetDp = bottomPx / density
            view.onApplyWindowInsets(insets)
        }
        decor.requestApplyInsets()
    }

    fun detach(activity: Activity) {
        if (activityRef === activity) activityRef = null
    }

    @Volatile
    private var backSeq: Long = 0L

    fun requestBack() {
        backSeq += 1
    }

    @Suppress("UNUSED_PARAMETER")
    @JvmStatic
    fun backRequestSeq(context: Context): Long = backSeq

    @JvmStatic
    fun finishActivity(context: Context) {
        (context as? Activity)?.finish()
    }

    @Suppress("UNUSED_PARAMETER")
    @JvmStatic
    fun topInset(context: Context): Float = topInsetDp

    @Suppress("UNUSED_PARAMETER")
    @JvmStatic
    fun bottomInset(context: Context): Float = bottomInsetDp

    @JvmStatic
    fun hasAllFilesAccess(context: Context): Boolean {
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Environment.isExternalStorageManager()
        } else {
            context.checkSelfPermission(Manifest.permission.WRITE_EXTERNAL_STORAGE) ==
                PackageManager.PERMISSION_GRANTED
        }
    }

    @JvmStatic
    fun requestAllFilesAccess(context: Context) {
        val activity = (context as? Activity) ?: activityRef ?: return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val intent = Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION)
                .setData(Uri.parse("package:${context.packageName}"))
            try {
                activity.startActivity(intent)
            } catch (_: ActivityNotFoundException) {
                activity.startActivity(Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION))
            }
        } else {
            activity.requestPermissions(
                arrayOf(Manifest.permission.WRITE_EXTERNAL_STORAGE),
                REQ_STORAGE
            )
        }
    }

    @JvmStatic
    fun openFile(context: Context, path: String, mime: String) {
        val activity = (context as? Activity) ?: activityRef ?: return
        try {
            val uri = FileProvider.getUriForFile(
                context,
                "${context.packageName}.fileprovider",
                File(path)
            )
            val intent = Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, mime)
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            activity.startActivity(intent)
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(context, "Keine App für diesen Dateityp", Toast.LENGTH_SHORT).show()
        } catch (_: Exception) {
            Toast.makeText(context, "Datei kann nicht geöffnet werden", Toast.LENGTH_SHORT).show()
        }
    }
}
