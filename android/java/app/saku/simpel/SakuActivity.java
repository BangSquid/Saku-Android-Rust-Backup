package app.saku.simpel;

import android.app.NativeActivity;
import android.content.Context;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.InputMethodManager;

public class SakuActivity extends NativeActivity {
    private View mInputView;
    private Runnable mShowImeRunnable;
    private Runnable mRetryImeRunnable;
    private volatile boolean mWantKeyboard = false;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        // Set FLAG_SECURE before NativeActivity takes the window surface.
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        super.onCreate(savedInstanceState);
    }

    @Override
    public void addContentView(View view, ViewGroup.LayoutParams params) {
        super.addContentView(view, params);
        if (view != null && view.onCheckIsTextEditor()) {
            mInputView = view;
            view.setFocusable(true);
            view.setFocusableInTouchMode(true);
            view.setOnFocusChangeListener((v, hasFocus) -> {
                if (hasFocus && mWantKeyboard) {
                    scheduleShowIme(v);
                } else {
                    cancelShowIme(v);
                }
            });
        }
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (!hasFocus) {
            if (mInputView != null) {
                cancelShowIme(mInputView);
            }
            return;
        }
        if (mWantKeyboard && mInputView != null && mInputView.hasFocus()) {
            scheduleShowIme(mInputView);
        }
    }

    @Override
    protected void onPause() {
        mWantKeyboard = false;
        if (mInputView != null) {
            cancelShowIme(mInputView);
        }
        super.onPause();
    }

    public void requestShowKeyboard() {
        mWantKeyboard = true;
        runOnUiThread(() -> {
            View v = mInputView;
            if (v == null) {
                return;
            }
            v.setFocusable(true);
            v.setFocusableInTouchMode(true);
            if (!v.hasFocus()) {
                v.requestFocus();
            }
            scheduleShowIme(v);
        });
    }

    public void requestHideKeyboard() {
        mWantKeyboard = false;
        runOnUiThread(() -> {
            View v = mInputView;
            if (v != null) {
                cancelShowIme(v);
                v.clearFocus();
            }
            View tokenView = (v != null) ? v : getWindow().getDecorView();
            InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
            if (imm != null && tokenView != null && tokenView.getWindowToken() != null) {
                imm.hideSoftInputFromWindow(tokenView.getWindowToken(), 0);
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                WindowInsetsController controller = (v != null) ? v.getWindowInsetsController() : null;
                if (controller == null) {
                    controller = getWindow().getInsetsController();
                }
                if (controller != null) {
                    controller.hide(WindowInsets.Type.ime());
                }
            }
        });
    }

    private void cancelShowIme(View v) {
        if (mShowImeRunnable != null) {
            v.removeCallbacks(mShowImeRunnable);
            mShowImeRunnable = null;
        }
        if (mRetryImeRunnable != null) {
            v.removeCallbacks(mRetryImeRunnable);
            mRetryImeRunnable = null;
        }
    }

    private void scheduleShowIme(View v) {
        cancelShowIme(v);
        mShowImeRunnable = () -> showImeNow(v, false);
        mRetryImeRunnable = () -> showImeNow(v, true);
        // Post to next UI looper turn so ViewRootImpl's MSG_CHECK_FOCUS finishes serving v.
        v.post(mShowImeRunnable);
        v.postDelayed(mRetryImeRunnable, 120);
    }

    private void showImeNow(View v, boolean isRetry) {
        if (!mWantKeyboard || !v.hasFocus() || !hasWindowFocus()) {
            return;
        }
        if (isRetry && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            WindowInsets rootInsets = v.getRootWindowInsets();
            if (rootInsets != null && rootInsets.isVisible(WindowInsets.Type.ime())) {
                return;
            }
        }
        InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
        if (imm != null) {
            if (isRetry || !imm.isActive(v)) {
                imm.restartInput(v);
            }
            boolean shown = imm.showSoftInput(v, InputMethodManager.SHOW_IMPLICIT);
            if (!shown) {
                imm.showSoftInput(v, 0);
            }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            WindowInsetsController controller = v.getWindowInsetsController();
            if (controller == null) {
                controller = getWindow().getInsetsController();
            }
            if (controller != null) {
                controller.show(WindowInsets.Type.ime());
            }
        }
    }
}
