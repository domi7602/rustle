package com.rustle.explorer

import android.app.NativeActivity
import android.os.Bundle
import android.os.SystemClock
import android.view.KeyEvent

class MainActivity : NativeActivity() {

    companion object {
        init {
            System.loadLibrary("rustle")
        }
    }

    private var lastBackAt = 0L

    private fun handleBack() {
        val now = SystemClock.uptimeMillis()
        if (now - lastBackAt < 300L) return
        lastBackAt = now
        AndroidBridge.requestBack()
    }

    @Suppress("DEPRECATION", "OVERRIDE_DEPRECATION")
    override fun onBackPressed() {
        handleBack()
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent?): Boolean {
        if (keyCode == KeyEvent.KEYCODE_BACK) {
            handleBack()
            return true
        }
        return super.onKeyDown(keyCode, event)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        AndroidBridge.attach(this)
    }

    override fun onDestroy() {
        AndroidBridge.detach(this)
        super.onDestroy()
    }
}
