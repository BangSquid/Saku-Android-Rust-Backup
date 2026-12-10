package app.saku.simpel;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

public class SakuNotifActionReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        if (context == null || intent == null) {
            return;
        }
        String action = intent.getAction();
        if (!SakuBankDetector.ACTION_DISMISS_TX.equals(action)) {
            return;
        }
        String txId = intent.getStringExtra(SakuBankDetector.EXTRA_NOTIF_TX_ID);
        int notifId = intent.getIntExtra(SakuBankDetector.EXTRA_NOTIF_ID, 0);
        Context appCtx = context.getApplicationContext();
        SakuBankDetector.dismissPendingById(appCtx, txId);
        SakuBankDetector.cancelSystemNotification(appCtx, notifId);
        SakuActivity.notifyAutoDetectChangedFromBackground();
    }
}
