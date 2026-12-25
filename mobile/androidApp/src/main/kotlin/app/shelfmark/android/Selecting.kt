package app.shelfmark.android

import android.os.SystemClock
import android.view.ActionMode
import android.view.Menu
import android.view.MenuInflater
import android.view.View
import android.view.ViewConfiguration
import app.shelfmark.library.Quote

private const val SETTLING = 100L

class Selected(
    val quote: Quote,
    val isLow: Boolean,
)

class SelectionMode(
    private val callback: ActionMode.Callback,
    private val onShow: (Long) -> Unit,
    private val onHide: () -> Unit,
) : ActionMode() {
    private var over = false
    private var hidden = 0L

    init {
        type = TYPE_FLOATING
        invalidate()
    }

    override fun finish() {
        if (over) return
        over = true
        onHide()
        callback.onDestroyActionMode(this)
    }

    override fun hide(duration: Long) {
        hidden = SystemClock.uptimeMillis() + if (duration < 0) ViewConfiguration.getDefaultActionModeHideDuration() else duration
        onHide()
        invalidate()
    }

    override fun invalidate() = onShow((hidden - SystemClock.uptimeMillis()).coerceAtLeast(SETTLING))

    override fun invalidateContentRect() = invalidate()

    override fun setTitle(title: CharSequence?) = Unit

    override fun setTitle(title: Int) = Unit

    override fun setSubtitle(subtitle: CharSequence?) = Unit

    override fun setSubtitle(subtitle: Int) = Unit

    override fun setCustomView(view: View?) = Unit

    override fun getMenu(): Menu? = null

    override fun getTitle(): CharSequence? = null

    override fun getSubtitle(): CharSequence? = null

    override fun getCustomView(): View? = null

    override fun getMenuInflater(): MenuInflater? = null
}
