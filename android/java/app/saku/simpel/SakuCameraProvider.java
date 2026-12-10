package app.saku.simpel;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;

import java.io.File;
import java.io.FileNotFoundException;

/** Grants an external camera app access to one private temporary receipt image. */
public final class SakuCameraProvider extends ContentProvider {
    private static final String AUTHORITY = "app.saku.simpel.saku-camera";
    private static final String PHOTO_NAME = "receipt-camera.jpg";

    public static Uri receiptUri(Context context) {
        return new Uri.Builder()
                .scheme("content")
                .authority(AUTHORITY)
                .appendPath(PHOTO_NAME)
                .build();
    }

    public static File receiptFile(Context context) {
        return new File(context.getCacheDir(), PHOTO_NAME);
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public String getType(Uri uri) {
        return "image/jpeg";
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (getContext() == null || uri.getPathSegments().size() != 1
                || !PHOTO_NAME.equals(uri.getLastPathSegment())) {
            throw new FileNotFoundException("Unknown camera output");
        }
        File file = receiptFile(getContext());
        File parent = file.getParentFile();
        if (parent == null || (!parent.exists() && !parent.mkdirs())) {
            throw new FileNotFoundException("Cannot prepare camera output");
        }
        int flags = ParcelFileDescriptor.MODE_CREATE | ParcelFileDescriptor.MODE_TRUNCATE;
        flags |= mode != null && mode.contains("r")
                ? ParcelFileDescriptor.MODE_READ_WRITE
                : ParcelFileDescriptor.MODE_WRITE_ONLY;
        return ParcelFileDescriptor.open(file, flags);
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection,
            String[] selectionArgs, String sortOrder) {
        return null;
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        return null;
    }

    @Override
    public int delete(Uri uri, String selection, String[] selectionArgs) {
        File file = getContext() != null ? receiptFile(getContext()) : null;
        return file != null && file.delete() ? 1 : 0;
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        return 0;
    }
}
