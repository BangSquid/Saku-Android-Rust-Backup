package app.saku.simpel;

import android.app.Notification;
import android.os.Bundle;
import android.service.notification.NotificationListenerService;
import android.service.notification.StatusBarNotification;

public class SakuNotificationService extends NotificationListenerService {
    @Override
    public void onListenerConnected() {
        super.onListenerConnected();
        SakuActivity.notifyAutoDetectChangedFromBackground();
    }

    @Override
    public void onListenerDisconnected() {
        super.onListenerDisconnected();
        SakuActivity.notifyAutoDetectChangedFromBackground();
    }

    @Override
    public void onNotificationPosted(StatusBarNotification sbn) {
        if (sbn == null || sbn.isOngoing()) {
            return;
        }
        try {
            Notification n = sbn.getNotification();
            if (n == null || (n.flags & Notification.FLAG_GROUP_SUMMARY) != 0) {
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
            long postTime = sbn.getPostTime() > 0L ? sbn.getPostTime() : System.currentTimeMillis();
            SakuBankDetector.onNotificationPosted(
                    getApplicationContext(), pkg, title, text, bigText, postTime);
        } catch (Throwable ignored) {
        }
    }
}
