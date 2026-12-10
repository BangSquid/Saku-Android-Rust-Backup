package app.saku.simpel;

import android.app.NativeActivity;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Rect;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.provider.MediaStore;
import android.provider.OpenableColumns;
import android.provider.Settings;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewTreeObserver;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.view.inputmethod.InputMethodManager;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLEncoder;
import java.lang.ref.WeakReference;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import org.json.JSONArray;
import org.json.JSONObject;

public class SakuActivity extends NativeActivity {
    private static final int REQ_EXPORT_DOC = 9001;
    private static final int REQ_IMPORT_DOC = 9002;
    private static final int REQ_POST_NOTIF = 9003;
    private static final int REQ_WALLET_IMAGE = 9004;
    private static final int REQ_RECEIPT_IMAGE = 9005;
    private static final int REQ_RECEIPT_CAMERA = 9006;
    private static final String PREFS_ACTIVITY = "saku_activity_ui";
    private static final String KEY_ASKED_POST_NOTIF = "asked_post_notif_once";
    private static final String KEY_GIPHY_API_KEY = "giphy_api_key";
    private static final int MAX_IMPORT_BYTES = 5 * 1024 * 1024;
    private static final int MAX_IMAGE_BYTES = 25 * 1024 * 1024;
    private static final int MAX_CARD_GIF_BYTES = 5 * 1024 * 1024;
    private static final int MAX_GIPHY_RESULT_BYTES = 1536 * 1024;

    private View mInputView;
    private Runnable mShowImeRunnable;
    private Runnable mRetryImeRunnable;
    private volatile boolean mWantKeyboard = false;
    private volatile long mLastShowRequestMs = 0L;
    private boolean mLastImeVisible = false;
    private ViewTreeObserver.OnGlobalLayoutListener mImeLayoutListener;

    private byte[] mPendingExportBytes;
    private String mPendingExportName = "saku-backup.json";
    private String mPendingWalletImageId = "";
    private static WeakReference<SakuActivity> sInstance = new WeakReference<>(null);

    static {
        // Ensure Java ClassLoader binds all nativeOn* JNI methods on libsaku.so.
        try {
            System.loadLibrary("saku");
        } catch (Throwable ignored) {
        }
    }

    private static native void nativeOnKeyboardHidden();
    private static native void nativeOnImportJson(String jsonContent);
    private static native void nativeOnDocumentStatus(boolean success, String message);
    private static native void nativeOnClipboardText(String text);
    private static native void nativeOnAutoDetectState(String snapshotJson);
    private static native void nativeOnWalletImageSelected(String walletId, String path);
    private static native void nativeOnReceiptImageSelected(String path, String previewPath);
    private static native void nativeOnGiphySearchResults(String resultsJson, String status);

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        sInstance = new WeakReference<>(this);
        // Set FLAG_SECURE and prevent Android surface resize tearing during IME open/close.
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            getWindow().setSoftInputMode(
                    WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING
                            | WindowManager.LayoutParams.SOFT_INPUT_STATE_HIDDEN);
        } else {
            getWindow().setSoftInputMode(
                    WindowManager.LayoutParams.SOFT_INPUT_ADJUST_PAN
                            | WindowManager.LayoutParams.SOFT_INPUT_STATE_HIDDEN);
        }
        super.onCreate(savedInstanceState);
        attachImeVisibilityWatcher();
        handleNotificationActionIntent(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleNotificationActionIntent(intent);
    }

    private void handleNotificationActionIntent(Intent intent) {
        if (intent == null) {
            return;
        }
        String txId = intent.getStringExtra(SakuBankDetector.EXTRA_NOTIF_TX_ID);
        int notifId = intent.getIntExtra(SakuBankDetector.EXTRA_NOTIF_ID, 0);
        if (notifId != 0) {
            SakuBankDetector.cancelSystemNotification(getApplicationContext(), notifId);
            intent.removeExtra(SakuBankDetector.EXTRA_NOTIF_ID);
        }
        if (txId != null && !txId.trim().isEmpty()) {
            SakuBankDetector.setPendingOpenTxId(txId);
            intent.removeExtra(SakuBankDetector.EXTRA_NOTIF_TX_ID);
            refreshAutoDetectState();
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        sInstance = new WeakReference<>(this);
        if (SakuBankDetector.isNotificationAccessGranted(this)
                && !SakuBankDetector.isPostNotificationsGranted(this)) {
            android.content.SharedPreferences sp = getSharedPreferences(PREFS_ACTIVITY, MODE_PRIVATE);
            if (!sp.getBoolean(KEY_ASKED_POST_NOTIF, false)) {
                sp.edit().putBoolean(KEY_ASKED_POST_NOTIF, true).apply();
                requestPostNotifPermission();
            }
        }
        refreshAutoDetectState();
    }

    public void requestPostNotifPermission() {
        if (Build.VERSION.SDK_INT < 33) {
            refreshAutoDetectState();
            return;
        }
        runOnUiThread(() -> {
            try {
                if (checkSelfPermission("android.permission.POST_NOTIFICATIONS")
                        != android.content.pm.PackageManager.PERMISSION_GRANTED) {
                    requestPermissions(new String[] { "android.permission.POST_NOTIFICATIONS" }, REQ_POST_NOTIF);
                } else {
                    refreshAutoDetectState();
                }
            } catch (Throwable ignored) {
            }
        });
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] grantResults) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults);
        if (requestCode == REQ_POST_NOTIF) {
            refreshAutoDetectState();
        }
    }

    public static void notifyAutoDetectChangedFromBackground() {
        SakuActivity act = sInstance.get();
        if (act != null && !act.isFinishing()) {
            act.runOnUiThread(act::refreshAutoDetectState);
        }
    }

    public String getAutoDetectSnapshotJson() {
        return SakuBankDetector.buildSnapshotJson(getApplicationContext());
    }

    public void refreshAutoDetectState() {
        String snapshot = SakuBankDetector.buildSnapshotJson(getApplicationContext());
        try {
            nativeOnAutoDetectState(snapshot);
        } catch (UnsatisfiedLinkError ignored) {
        }
    }

    public void openNotificationAccessSettings() {
        runOnUiThread(() -> {
            if (Build.VERSION.SDK_INT >= 33 && !SakuBankDetector.isPostNotificationsGranted(this)) {
                requestPostNotifPermission();
            }
            try {
                startActivity(new Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS));
            } catch (Exception e) {
                try {
                    startActivity(new Intent(Settings.ACTION_SETTINGS));
                } catch (Exception ignored) {
                    safeDocumentStatus(false, "Tidak bisa membuka Pengaturan Notifikasi.");
                }
            }
        });
    }

    public void openAppDetailsSettings() {
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS);
                intent.setData(Uri.fromParts("package", getPackageName(), null));
                startActivity(intent);
            } catch (Exception ignored) {
                safeDocumentStatus(false, "Tidak bisa membuka Info Aplikasi.");
            }
        });
    }

    public void setAutoDetectMaster(String flag) {
        boolean enabled = "1".equals(flag) || "true".equalsIgnoreCase(flag);
        SakuBankDetector.setMasterEnabled(getApplicationContext(), enabled);
        refreshAutoDetectState();
    }

    public void toggleBankApp(String pkg) {
        SakuBankDetector.togglePackage(getApplicationContext(), pkg);
        refreshAutoDetectState();
    }

    public void setAllBankApps(String mode) {
        boolean all = "all".equalsIgnoreCase(mode) || "1".equals(mode) || "true".equalsIgnoreCase(mode);
        SakuBankDetector.setAllInstalledPackages(getApplicationContext(), all);
        refreshAutoDetectState();
    }

    public void dismissDetectedTx(String txId) {
        SakuBankDetector.dismissPendingById(getApplicationContext(), txId);
        refreshAutoDetectState();
    }

    public void clearAllDetectedTxs() {
        SakuBankDetector.clearAllPending(getApplicationContext());
        refreshAutoDetectState();
    }

    public void ackOpenDetectedTx(String txId) {
        SakuBankDetector.ackPendingOpenTxId(txId);
    }

    public void simulateDetectedTx() {
        if (Build.VERSION.SDK_INT >= 33 && !SakuBankDetector.isPostNotificationsGranted(this)) {
            requestPostNotifPermission();
        }
        SakuBankDetector.simulateSampleNotification(getApplicationContext());
        refreshAutoDetectState();
    }

    private void attachImeVisibilityWatcher() {
        View decor = getWindow().getDecorView();
        if (decor == null || mImeLayoutListener != null) {
            return;
        }
        mImeLayoutListener = () -> {
            boolean imeVisible = isImeCurrentlyVisible(decor);
            if (mLastImeVisible && !imeVisible) {
                mLastImeVisible = false;
                if (SystemClock.uptimeMillis() - mLastShowRequestMs > 380L) {
                    mWantKeyboard = false;
                    if (mInputView != null) {
                        cancelShowIme(mInputView);
                        mInputView.clearFocus();
                    }
                    try {
                        nativeOnKeyboardHidden();
                    } catch (UnsatisfiedLinkError ignored) {
                    }
                }
            } else if (imeVisible) {
                mLastImeVisible = true;
            }
        };
        decor.getViewTreeObserver().addOnGlobalLayoutListener(mImeLayoutListener);
    }

    private boolean isImeCurrentlyVisible(View v) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            WindowInsets insets = v.getRootWindowInsets();
            if (insets != null) {
                return insets.isVisible(WindowInsets.Type.ime());
            }
        }
        Rect visibleFrame = new Rect();
        v.getWindowVisibleDisplayFrame(visibleFrame);
        int decorH = v.getHeight();
        return decorH > 0 && (decorH - visibleFrame.height()) > (decorH * 0.18f);
    }

    @Override
    public void addContentView(View view, ViewGroup.LayoutParams params) {
        super.addContentView(view, params);
        attachImeVisibilityWatcher();
        if (view != null && view.onCheckIsTextEditor()) {
            mInputView = view;
            view.setFocusable(true);
            view.setFocusableInTouchMode(true);
            view.setOnFocusChangeListener((v, hasFocus) -> {
                if (hasFocus && mWantKeyboard) {
                    scheduleShowIme(v);
                } else if (!hasFocus) {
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
        mLastImeVisible = false;
        if (mInputView != null) {
            cancelShowIme(mInputView);
        }
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        if (sInstance.get() == this) {
            sInstance.clear();
        }
        View decor = getWindow() != null ? getWindow().getDecorView() : null;
        if (decor != null && mImeLayoutListener != null) {
            decor.getViewTreeObserver().removeOnGlobalLayoutListener(mImeLayoutListener);
            mImeLayoutListener = null;
        }
        clearPendingExportBytes();
        super.onDestroy();
    }

    public void requestShowKeyboard() {
        long now = SystemClock.uptimeMillis();
        if (mWantKeyboard && now - mLastShowRequestMs < 160L) {
            return;
        }
        mWantKeyboard = true;
        mLastShowRequestMs = now;
        runOnUiThread(() -> {
            View v = mInputView;
            if (v == null) {
                return;
            }
            v.setFocusable(true);
            v.setFocusableInTouchMode(true);
            if (!v.hasFocus()) {
                if (!v.requestFocus()) {
                    scheduleShowIme(v);
                }
            } else {
                scheduleShowIme(v);
            }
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
        v.post(mShowImeRunnable);
        v.postDelayed(mRetryImeRunnable, 65);
    }

    private void showImeNow(View v, boolean isRetry) {
        if (!mWantKeyboard || !hasWindowFocus()) {
            return;
        }
        if (!v.hasFocus()) {
            v.requestFocus();
        }
        if (isRetry && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            WindowInsets rootInsets = v.getRootWindowInsets();
            if (rootInsets != null && rootInsets.isVisible(WindowInsets.Type.ime())) {
                return;
            }
        }
        InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
        if (imm != null) {
            boolean shown = imm.showSoftInput(v, 0);
            if (!shown) {
                imm.showSoftInput(v, InputMethodManager.SHOW_IMPLICIT);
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

    private void clearPendingExportBytes() {
        if (mPendingExportBytes != null) {
            Arrays.fill(mPendingExportBytes, (byte) 0);
            mPendingExportBytes = null;
        }
    }

    public void exportDocument(String fileName, String mimeType, String content) {
        runOnUiThread(() -> {
            clearPendingExportBytes();
            mPendingExportBytes = content != null
                    ? content.getBytes(StandardCharsets.UTF_8)
                    : new byte[0];
            mPendingExportName = (fileName != null && !fileName.isEmpty())
                    ? fileName
                    : "saku-backup.json";
            try {
                Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType((mimeType != null && !mimeType.isEmpty()) ? mimeType : "application/json");
                intent.putExtra(Intent.EXTRA_TITLE, mPendingExportName);
                startActivityForResult(intent, REQ_EXPORT_DOC);
            } catch (Exception e) {
                clearPendingExportBytes();
                safeDocumentStatus(false, "Pemilih file penyimpanan tidak tersedia di perangkat ini.");
            }
        });
    }

    public void pickImportDocument() {
        runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("*/*");
                intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
                        "application/json",
                        "text/plain",
                        "application/octet-stream"
                });
                startActivityForResult(intent, REQ_IMPORT_DOC);
            } catch (Exception e) {
                safeDocumentStatus(false, "Tidak dapat membuka pemilih file.");
            }
        });
    }

    public void pickWalletCardImage(String walletId) {
        runOnUiThread(() -> {
            mPendingWalletImageId = walletId != null ? walletId : "";
            try {
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("image/*");
                intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
                        "image/jpeg", "image/png", "image/webp", "image/gif"
                });
                startActivityForResult(intent, REQ_WALLET_IMAGE);
            } catch (Exception e) {
                mPendingWalletImageId = "";
            }
        });
    }

    public void pickReceiptPhoto(String useCamera) {
        runOnUiThread(() -> {
            try {
                if ("1".equals(useCamera)) {
                    Intent camera = new Intent(MediaStore.ACTION_IMAGE_CAPTURE);
                    Uri output = SakuCameraProvider.receiptUri(this);
                    camera.putExtra(MediaStore.EXTRA_OUTPUT, output);
                    camera.setClipData(ClipData.newRawUri("receipt", output));
                    camera.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
                    if (camera.resolveActivity(getPackageManager()) != null) {
                        startActivityForResult(camera, REQ_RECEIPT_CAMERA);
                    } else {
                        nativeOnReceiptImageSelected("", "");
                    }
                } else {
                    Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                    intent.addCategory(Intent.CATEGORY_OPENABLE);
                    intent.setType("image/*");
                    intent.putExtra(Intent.EXTRA_MIME_TYPES, new String[] {
                            "image/jpeg", "image/png", "image/webp", "image/gif"
                    });
                    startActivityForResult(intent, REQ_RECEIPT_IMAGE);
                }
            } catch (Exception e) {
                try {
                    nativeOnReceiptImageSelected("", "");
                } catch (UnsatisfiedLinkError ignored) {
                }
            }
        });
    }

    public String getGiphyApiKey() {
        return getSharedPreferences(PREFS_ACTIVITY, MODE_PRIVATE)
                .getString(KEY_GIPHY_API_KEY, "");
    }

    public void saveGiphyApiKey(String key) {
        String clean = key != null ? key.trim() : "";
        if (clean.length() > 160) {
            clean = clean.substring(0, 160);
        }
        getSharedPreferences(PREFS_ACTIVITY, MODE_PRIVATE)
                .edit()
                .putString(KEY_GIPHY_API_KEY, clean)
                .apply();
    }

    public void searchGiphy(String query, String apiKey) {
        String cleanQuery = query != null ? query.trim() : "";
        String cleanKey = apiKey != null ? apiKey.trim() : "";
        new Thread(() -> {
            HttpURLConnection connection = null;
            try {
                if (cleanQuery.isEmpty() || cleanKey.isEmpty()) {
                    nativeOnGiphySearchResults("[]", "Kata kunci dan API key GIPHY perlu diisi.");
                    return;
                }
                if (cleanQuery.codePointCount(0, cleanQuery.length()) > 50) {
                    nativeOnGiphySearchResults("[]", "Kata kunci GIF maksimal 50 karakter.");
                    return;
                }
                String endpoint = "https://api.giphy.com/v1/gifs/search?api_key="
                        + URLEncoder.encode(cleanKey, StandardCharsets.UTF_8)
                        + "&q=" + URLEncoder.encode(cleanQuery, StandardCharsets.UTF_8)
                        + "&limit=8&rating=g";
                connection = (HttpURLConnection) new URL(endpoint).openConnection();
                connection.setRequestMethod("GET");
                connection.setConnectTimeout(5000);
                connection.setReadTimeout(5000);
                connection.setRequestProperty("Accept", "application/json");
                int responseCode = connection.getResponseCode();
                if (responseCode < 200 || responseCode >= 300) {
                    nativeOnGiphySearchResults("[]", responseCode == 401 || responseCode == 403
                            ? "API key GIPHY tidak valid atau belum aktif."
                            : (responseCode == 414
                                    ? "Kata kunci GIF maksimal 50 karakter."
                                    : "GIPHY belum bisa dijangkau. Coba lagi nanti."));
                    return;
                }
                String body = new String(readLimited(connection.getInputStream(), 1024 * 1024), StandardCharsets.UTF_8);
                JSONArray data = new JSONObject(body).optJSONArray("data");
                JSONArray results = new JSONArray();
                if (data != null) {
                    File gifDir = new File(getFilesDir(), "giphy");
                    if (!gifDir.exists() && !gifDir.mkdirs()) {
                        nativeOnGiphySearchResults("[]", "Folder GIF Saku tidak bisa dibuat.");
                        return;
                    }
                    for (int i = 0; i < data.length() && results.length() < 4; i++) {
                        JSONObject gif = data.optJSONObject(i);
                        JSONObject images = gif != null ? gif.optJSONObject("images") : null;
                        JSONObject fixedWidth = images != null ? images.optJSONObject("fixed_width") : null;
                        if (fixedWidth == null && images != null) {
                            fixedWidth = images.optJSONObject("fixed_width_downsampled");
                        }
                        String mediaUrl = fixedWidth != null ? fixedWidth.optString("url", "") : "";
                        String localPath = downloadGiphyGif(mediaUrl, gifDir, i);
                        if (localPath == null) {
                            continue;
                        }
                        String previewPath = createGiphyStillPreview(new File(localPath), gifDir, i);
                        JSONObject result = new JSONObject();
                        result.put("path", localPath);
                        result.put("preview_path", previewPath != null ? previewPath : localPath);
                        results.put(result);
                    }
                }
                nativeOnGiphySearchResults(results.toString(), "");
            } catch (Exception e) {
                try {
                    nativeOnGiphySearchResults("[]", "Pencarian GIF gagal. Periksa koneksi dan API key GIPHY.");
                } catch (UnsatisfiedLinkError ignored) {
                }
            } finally {
                if (connection != null) {
                    connection.disconnect();
                }
            }
        }, "Saku-GIPHY-Search").start();
    }

    private String downloadGiphyGif(String mediaUrl, File outputDir, int index) {
        HttpURLConnection connection = null;
        try {
            URL url = new URL(mediaUrl);
            String host = url.getHost();
            boolean trustedHost = host.equals("giphy.com") || host.endsWith(".giphy.com")
                    || host.equals("giphyusercontent.com") || host.endsWith(".giphyusercontent.com");
            if (!"https".equalsIgnoreCase(url.getProtocol()) || !trustedHost) {
                return null;
            }
            connection = (HttpURLConnection) url.openConnection();
            connection.setConnectTimeout(4500);
            connection.setReadTimeout(5000);
            File output = new File(outputDir, "giphy_" + System.currentTimeMillis() + "_" + index + ".gif");
            try (InputStream input = connection.getInputStream(); OutputStream out = new FileOutputStream(output)) {
                byte[] buffer = new byte[8192];
                int total = 0;
                int count;
                while ((count = input.read(buffer)) != -1) {
                    total += count;
                    if (total > MAX_GIPHY_RESULT_BYTES) {
                        output.delete();
                        return null;
                    }
                    out.write(buffer, 0, count);
                }
                if (total < 12) {
                    output.delete();
                    return null;
                }
            }
            return output.getAbsolutePath();
        } catch (Exception ignored) {
            return null;
        } finally {
            if (connection != null) {
                connection.disconnect();
            }
        }
    }

    private String createGiphyStillPreview(File gifFile, File outputDir, int index) {
        BitmapFactory.Options bounds = new BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(gifFile.getAbsolutePath(), bounds);
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) {
            return null;
        }
        int sample = 1;
        while (bounds.outWidth / sample > 320 || bounds.outHeight / sample > 320) {
            sample *= 2;
        }
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inSampleSize = sample;
        options.inPreferredConfig = Bitmap.Config.RGB_565;
        Bitmap bitmap = BitmapFactory.decodeFile(gifFile.getAbsolutePath(), options);
        if (bitmap == null) {
            return null;
        }
        File preview = new File(outputDir, gifFile.getName() + ".preview.jpg");
        boolean saved = false;
        try (OutputStream output = new FileOutputStream(preview)) {
            saved = bitmap.compress(Bitmap.CompressFormat.JPEG, 78, output);
            output.flush();
        } catch (Exception ignored) {
        } finally {
            bitmap.recycle();
        }
        if (!saved || !preview.exists() || preview.length() == 0) {
            preview.delete();
            return null;
        }
        return preview.getAbsolutePath();
    }

    private byte[] readLimited(InputStream input, int maxBytes) throws Exception {
        try (InputStream in = input; ByteArrayOutputStream bytes = new ByteArrayOutputStream()) {
            byte[] buffer = new byte[8192];
            int total = 0;
            int count;
            while ((count = in.read(buffer)) != -1) {
                total += count;
                if (total > maxBytes) {
                    throw new Exception("response too large");
                }
                bytes.write(buffer, 0, count);
            }
            return bytes.toByteArray();
        }
    }

    private String copyUriToPrivateFile(Uri uri, String folder, String prefix) throws Exception {
        String mime = getContentResolver().getType(uri);
        String extension = "image/webp".equals(mime) ? ".webp"
                : "image/png".equals(mime) ? ".png"
                : "image/gif".equals(mime) ? ".gif" : ".jpg";
        File directory = new File(getFilesDir(), folder);
        if (!directory.exists() && !directory.mkdirs()) {
            throw new Exception("cannot create private folder");
        }
        File destination = new File(directory, prefix + System.currentTimeMillis() + extension);
        try (InputStream input = getContentResolver().openInputStream(uri);
                OutputStream output = new FileOutputStream(destination)) {
            if (input == null) {
                throw new Exception("cannot open image");
            }
            byte[] buffer = new byte[16384];
            int total = 0;
            int count;
            int maxBytes = "card-art".equals(folder) && "image/gif".equals(mime)
                    ? MAX_CARD_GIF_BYTES : MAX_IMAGE_BYTES;
            while ((count = input.read(buffer)) != -1) {
                total += count;
                if (total > maxBytes) {
                    destination.delete();
                    throw new Exception("image too large");
                }
                output.write(buffer, 0, count);
            }
        } catch (Exception e) {
            destination.delete();
            throw e;
        }
        boolean isGif = "image/gif".equalsIgnoreCase(mime) || hasGifSignature(destination);
        if ("card-art".equals(folder) && isGif) {
            if (destination.length() > MAX_CARD_GIF_BYTES) {
                destination.delete();
                throw new Exception("gif too large");
            }
            BitmapFactory.Options bounds = new BitmapFactory.Options();
            bounds.inJustDecodeBounds = true;
            BitmapFactory.decodeFile(destination.getAbsolutePath(), bounds);
            if (bounds.outWidth > 1600 || bounds.outHeight > 1600) {
                destination.delete();
                throw new Exception("gif dimensions too large");
            }
        }
        if (isGif && !destination.getName().toLowerCase().endsWith(".gif")) {
            File gifDestination = new File(directory, prefix + System.currentTimeMillis() + ".gif");
            if (!destination.renameTo(gifDestination)) {
                destination.delete();
                throw new Exception("cannot preserve gif format");
            }
            destination = gifDestination;
        }
        if (!isGif) {
            File resized = downsampleImageIfNeeded(destination, "receipts".equals(folder) ? 1800 : 1200);
            if (resized != null) {
                return resized.getAbsolutePath();
            }
        }
        return destination.getAbsolutePath();
    }

    private boolean hasGifSignature(File source) {
        byte[] signature = new byte[6];
        try (InputStream input = new FileInputStream(source)) {
            if (input.read(signature) != signature.length) {
                return false;
            }
        } catch (Exception ignored) {
            return false;
        }
        return signature[0] == 'G' && signature[1] == 'I' && signature[2] == 'F'
                && signature[3] == '8' && (signature[4] == '7' || signature[4] == '9')
                && signature[5] == 'a';
    }

    private String copyFileToPrivateFile(File source, String folder, String prefix) throws Exception {
        File directory = new File(getFilesDir(), folder);
        if (!directory.exists() && !directory.mkdirs()) {
            throw new Exception("cannot create private folder");
        }
        File destination = new File(directory, prefix + System.currentTimeMillis() + ".jpg");
        try (InputStream input = new FileInputStream(source); OutputStream output = new FileOutputStream(destination)) {
            byte[] buffer = new byte[16384];
            int total = 0;
            int count;
            while ((count = input.read(buffer)) != -1) {
                total += count;
                if (total > MAX_IMAGE_BYTES) {
                    destination.delete();
                    throw new Exception("image too large");
                }
                output.write(buffer, 0, count);
            }
        }
        File resized = downsampleImageIfNeeded(destination, 1800);
        return resized != null ? resized.getAbsolutePath() : destination.getAbsolutePath();
    }

    private File downsampleImageIfNeeded(File source, int maxDimension) {
        BitmapFactory.Options bounds = new BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(source.getAbsolutePath(), bounds);
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0
                || (bounds.outWidth <= maxDimension && bounds.outHeight <= maxDimension)) {
            return null;
        }
        int sample = 1;
        while (bounds.outWidth / sample > maxDimension * 2
                || bounds.outHeight / sample > maxDimension * 2) {
            sample *= 2;
        }
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inSampleSize = sample;
        options.inPreferredConfig = Bitmap.Config.RGB_565;
        Bitmap bitmap = BitmapFactory.decodeFile(source.getAbsolutePath(), options);
        if (bitmap == null) {
            return null;
        }
        File resized = new File(source.getParentFile(), source.getName() + ".resized.jpg");
        boolean saved = false;
        try (OutputStream output = new FileOutputStream(resized)) {
            saved = bitmap.compress(Bitmap.CompressFormat.JPEG, 88, output);
            output.flush();
        } catch (Exception ignored) {
        } finally {
            bitmap.recycle();
        }
        if (!saved || !resized.exists() || resized.length() == 0) {
            resized.delete();
            return null;
        }
        source.delete();
        return resized;
    }

    private void copyOcrAssets() throws Exception {
        File directory = new File(getFilesDir(), "ocr");
        if (!directory.exists() && !directory.mkdirs()) {
            throw new Exception("cannot create OCR folder");
        }
        copyOcrAssetIfNeeded("text-detection.rten", new File(directory, "text-detection.rten"), 2_000_000L);
        copyOcrAssetIfNeeded("text-recognition.rten", new File(directory, "text-recognition.rten"), 8_000_000L);
    }

    private void copyOcrAssetIfNeeded(String name, File destination, long minBytes) throws Exception {
        if (destination.exists() && destination.length() >= minBytes) {
            return;
        }
        File temp = new File(destination.getParentFile(), name + ".tmp");
        try (InputStream input = getAssets().open("ocr/" + name); OutputStream output = new FileOutputStream(temp)) {
            byte[] buffer = new byte[32768];
            int count;
            while ((count = input.read(buffer)) != -1) {
                output.write(buffer, 0, count);
            }
        }
        if (!temp.renameTo(destination)) {
            temp.delete();
            throw new Exception("cannot install OCR model");
        }
    }

    private void importWalletImageAsync(Uri uri, String walletId) {
        new Thread(() -> {
            try {
                String path = copyUriToPrivateFile(uri, "card-art", "card_");
                nativeOnWalletImageSelected(walletId, path);
            } catch (Exception e) {
                try {
                    nativeOnDocumentStatus(false, "Gambar terlalu besar atau tidak dapat dibaca.");
                } catch (UnsatisfiedLinkError ignored) {
                }
            }
        }, "Saku-Card-Image-Import").start();
    }

    private void importReceiptImageAsync(Uri uri) {
        new Thread(() -> {
            try {
                String path = copyUriToPrivateFile(uri, "receipts", "receipt_");
                String previewPath = createReceiptPreview(path);
                try {
                    copyOcrAssets();
                } catch (Exception ignored) {
                }
                nativeOnReceiptImageSelected(path, previewPath != null ? previewPath : path);
            } catch (Exception e) {
                try {
                    nativeOnReceiptImageSelected("", "");
                } catch (UnsatisfiedLinkError ignored) {
                }
            }
        }, "Saku-Receipt-Import").start();
    }

    private void importCameraReceiptAsync(File cameraFile) {
        new Thread(() -> {
            try {
                String path = copyFileToPrivateFile(cameraFile, "receipts", "receipt_camera_");
                String previewPath = createReceiptPreview(path);
                try {
                    copyOcrAssets();
                } catch (Exception ignored) {
                }
                nativeOnReceiptImageSelected(path, previewPath != null ? previewPath : path);
            } catch (Exception e) {
                try {
                    nativeOnReceiptImageSelected("", "");
                } catch (UnsatisfiedLinkError ignored) {
                }
            }
        }, "Saku-Camera-Receipt-Import").start();
    }

    private String createReceiptPreview(String sourcePath) {
        File source = new File(sourcePath);
        BitmapFactory.Options bounds = new BitmapFactory.Options();
        bounds.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(source.getAbsolutePath(), bounds);
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) {
            return null;
        }
        int sample = 1;
        while (bounds.outWidth / sample > 720 || bounds.outHeight / sample > 720) {
            sample *= 2;
        }
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inSampleSize = sample;
        options.inPreferredConfig = Bitmap.Config.RGB_565;
        Bitmap bitmap = BitmapFactory.decodeFile(source.getAbsolutePath(), options);
        if (bitmap == null) {
            return null;
        }
        File preview = new File(source.getParentFile(), source.getName() + ".preview.jpg");
        boolean saved = false;
        try (OutputStream output = new FileOutputStream(preview)) {
            saved = bitmap.compress(Bitmap.CompressFormat.JPEG, 78, output);
            output.flush();
        } catch (Exception ignored) {
        } finally {
            bitmap.recycle();
        }
        if (!saved || !preview.exists() || preview.length() == 0) {
            preview.delete();
            return null;
        }
        return preview.getAbsolutePath();
    }

    public void shareText(String title, String content) {
        runOnUiThread(() -> {
            try {
                Intent sendIntent = new Intent(Intent.ACTION_SEND);
                sendIntent.setType("text/plain");
                sendIntent.putExtra(Intent.EXTRA_SUBJECT, title != null ? title : "Backup Saku");
                sendIntent.putExtra(Intent.EXTRA_TEXT, content != null ? content : "");
                startActivity(Intent.createChooser(sendIntent, title != null ? title : "Bagikan Backup Saku"));
            } catch (Exception e) {
                safeDocumentStatus(false, "Aplikasi berbagi tidak ditemukan di perangkat ini.");
            }
        });
    }

    public void copyToClipboard(String text) {
        runOnUiThread(() -> {
            try {
                ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
                if (cm != null) {
                    cm.setPrimaryClip(ClipData.newPlainText("Saku Backup", text != null ? text : ""));
                    safeDocumentStatus(true, "Data disalin ke clipboard 📋");
                } else {
                    safeDocumentStatus(false, "Clipboard tidak tersedia.");
                }
            } catch (Exception e) {
                safeDocumentStatus(false, "Gagal menyalin ke clipboard.");
            }
        });
    }

    public void requestClipboardPaste() {
        runOnUiThread(() -> {
            String clipText = "";
            try {
                ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
                if (cm != null && cm.hasPrimaryClip()) {
                    ClipData clip = cm.getPrimaryClip();
                    if (clip != null && clip.getItemCount() > 0) {
                        CharSequence seq = clip.getItemAt(0).coerceToText(this);
                        if (seq != null) {
                            clipText = seq.toString();
                        }
                    }
                }
            } catch (Exception ignored) {
            }
            try {
                nativeOnClipboardText(clipText);
            } catch (UnsatisfiedLinkError ignored) {
            }
        });
    }

    private String queryDisplayName(Uri uri) {
        try (Cursor cursor = getContentResolver().query(uri, new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                String name = cursor.getString(0);
                if (name != null && !name.isEmpty()) {
                    return name;
                }
            }
        } catch (Exception ignored) {
        }
        return mPendingExportName;
    }

    private void safeDocumentStatus(boolean ok, String msg) {
        try {
            nativeOnDocumentStatus(ok, msg);
        } catch (UnsatisfiedLinkError ignored) {
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == REQ_EXPORT_DOC) {
            if (resultCode != RESULT_OK || data == null || data.getData() == null) {
                clearPendingExportBytes();
                return;
            }
            Uri uri = data.getData();
            byte[] payload = mPendingExportBytes;
            mPendingExportBytes = null;
            if (payload == null) {
                return;
            }
            try (OutputStream out = getContentResolver().openOutputStream(uri, "wt")) {
                if (out == null) {
                    safeDocumentStatus(false, "Gagal membuka file tujuan untuk menulis.");
                    return;
                }
                out.write(payload);
                out.flush();
                String name = queryDisplayName(uri);
                safeDocumentStatus(true, "File berhasil disimpan: " + name);
            } catch (Exception e) {
                safeDocumentStatus(false, "Gagal menyimpan file ke penyimpanan perangkat.");
            } finally {
                Arrays.fill(payload, (byte) 0);
            }
        } else if (requestCode == REQ_IMPORT_DOC) {
            if (resultCode != RESULT_OK || data == null || data.getData() == null) {
                return;
            }
            Uri uri = data.getData();
            byte[] buf = new byte[16384];
            try (InputStream in = getContentResolver().openInputStream(uri)) {
                if (in == null) {
                    safeDocumentStatus(false, "Gagal membuka file yang dipilih.");
                    return;
                }
                ByteArrayOutputStream baos = new ByteArrayOutputStream();
                int total = 0;
                int read;
                while ((read = in.read(buf)) != -1) {
                    total += read;
                    if (total > MAX_IMPORT_BYTES) {
                        safeDocumentStatus(false, "Ukuran file backup melebihi batas 5 MB.");
                        return;
                    }
                    baos.write(buf, 0, read);
                }
                byte[] raw = baos.toByteArray();
                String text = new String(raw, StandardCharsets.UTF_8);
                Arrays.fill(raw, (byte) 0);
                try {
                    nativeOnImportJson(text);
                } catch (UnsatisfiedLinkError ignored) {
                }
            } catch (Exception e) {
                safeDocumentStatus(false, "Gagal membaca file backup dari penyimpanan.");
            } finally {
                Arrays.fill(buf, (byte) 0);
            }
        } else if (requestCode == REQ_WALLET_IMAGE) {
            if (resultCode != RESULT_OK || data == null || data.getData() == null) {
                mPendingWalletImageId = "";
                return;
            }
            String walletId = mPendingWalletImageId;
            mPendingWalletImageId = "";
            importWalletImageAsync(data.getData(), walletId);
        } else if (requestCode == REQ_RECEIPT_IMAGE) {
            if (resultCode != RESULT_OK || data == null || data.getData() == null) {
                try {
                    nativeOnReceiptImageSelected("", "");
                } catch (UnsatisfiedLinkError ignored) {
                }
                return;
            }
            importReceiptImageAsync(data.getData());
        } else if (requestCode == REQ_RECEIPT_CAMERA) {
            if (resultCode != RESULT_OK) {
                try {
                    nativeOnReceiptImageSelected("", "");
                } catch (UnsatisfiedLinkError ignored) {
                }
                return;
            }
            importCameraReceiptAsync(SakuCameraProvider.receiptFile(this));
        }
    }
}
