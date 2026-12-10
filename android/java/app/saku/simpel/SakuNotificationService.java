package app.saku.simpel;

import android.app.Notification;
import android.os.Bundle;
import android.service.notification.NotificationListenerService;
import android.service.notification.StatusBarNotification;

public class SakuNotificationService extends NotificationListenerService {
    private static final long MAX_STALE_AGE_MS = 25_000L;
    private static final long FUTURE_SKEW_TOLERANCE_MS = 60_000L;
    private volatile long mConnectedAtMs = System.currentTimeMillis();

    @Override
    public void onListenerConnected() {
        super.onListenerConnected();
        mConnectedAtMs = System.currentTimeMillis();
        SakuActivity.notifyAutoDetectChangedFromBackground();
    }

    @Override
    public void onListenerDisconnected() {
        super.onListenerDisconnected();
        SakuActivity.notifyAutoDetectChangedFromBackground();
    }

    private static boolean isIgnoredCategory(String category) {
        if (category == null || category.isEmpty()) {
            return false;
        }
        return Notification.CATEGORY_PROMO.equals(category)
                || Notification.CATEGORY_RECOMMENDATION.equals(category)
                || Notification.CATEGORY_SOCIAL.equals(category)
                || Notification.CATEGORY_PROGRESS.equals(category)
                || Notification.CATEGORY_TRANSPORT.equals(category)
                || Notification.CATEGORY_SERVICE.equals(category)
                || Notification.CATEGORY_CALL.equals(category)
                || Notification.CATEGORY_ALARM.equals(category)
                || Notification.CATEGORY_SYSTEM.equals(category);
    }

    @Override
    public void onNotificationPosted(StatusBarNotification sbn) {
        if (sbn == null || sbn.isOngoing()) {
            return;
        }
        try {
            Notification n = sbn.getNotification();
            if (n == null) {
                return;
            }
            if ((n.flags & (Notification.FLAG_GROUP_SUMMARY
                    | Notification.FLAG_ONGOING_EVENT
                    | Notification.FLAG_NO_CLEAR)) != 0) {
                return;
            }
            if (isIgnoredCategory(n.category)) {
                return;
            }

            long now = System.currentTimeMillis();
            long postTime = sbn.getPostTime();
            long minAllowed = Math.max(mConnectedAtMs - 1_500L, now - MAX_STALE_AGE_MS);
            if (postTime <= 0L || postTime < minAllowed || postTime > now + FUTURE_SKEW_TOLERANCE_MS) {
                return;
            }

            Bundle extras = n.extras;
            if (extras == null) {
                return;
            }
            String pkg = sbn.getPackageName();
            CharSequence titleCs = extras.getCharSequence(Notification.EXTRA_TITLE);
            CharSequence textCs = extras.getCharSequence(Notification.EXTRA_TEXT);
            CharSequence bigCs = extras.getCharSequence(Notification.EXTRA_BIG_TEXT);
            String title = titleCs != null ? titleCs.toString() : "";
            String text = textCs != null ? textCs.toString() : "";
            String bigText = bigCs != null ? bigCs.toString() : "";
            SakuBankDetector.onNotificationPosted(
                    getApplicationContext(), pkg, title, text, bigText, postTime);
        } catch (Throwable ignored) {
        }
    }
}
