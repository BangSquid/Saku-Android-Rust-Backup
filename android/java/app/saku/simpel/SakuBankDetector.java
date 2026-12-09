package app.saku.simpel;

import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.provider.Settings;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.concurrent.atomic.AtomicLong;
import java.util.regex.Pattern;
import org.json.JSONArray;
import org.json.JSONObject;

public final class SakuBankDetector {
    private static final String PREFS = "saku_autodetect";
    private static final String KEY_MASTER = "master_enabled";
    private static final String KEY_DISABLED = "disabled_pkgs_json";
    private static final String KEY_PENDING = "pending_queue_json";
    private static final String KEY_LAST_SIG = "last_sig";
    private static final String KEY_LAST_TS = "last_ts_ms";
    private static final int MAX_PENDING = 25;

    private static final AtomicLong SEQ = new AtomicLong(1L);
    private static final Pattern ACCOUNT_REDACT = Pattern.compile(
            "(?i)(?<!rp)(?<!rp\\s)(?<!rp\\.)(?<!rp\\.\\s)(?<!idr)(?<!idr\\s)\\b\\d{10,20}\\b");

    private static final class BankEntry {
        final String pkg;
        final String fallbackName;
        final int walletIndex; // 1 = Bank, 2 = E-Wallet, 3 = Investasi

        BankEntry(String pkg, String fallbackName, int walletIndex) {
            this.pkg = pkg;
            this.fallbackName = fallbackName;
            this.walletIndex = walletIndex;
        }
    }

    private static final class DiscoveredApp {
        final String pkg;
        final String name;
        final int walletIndex;

        DiscoveredApp(String pkg, String name, int walletIndex) {
            this.pkg = pkg;
            this.name = name;
            this.walletIndex = walletIndex;
        }
    }

    private static final BankEntry[] CATALOG = new BankEntry[] {
            // Banks & Digital Banks (walletIndex = 1)
            new BankEntry("com.bca.mybca.omni.android", "myBCA", 1),
            new BankEntry("com.bca", "BCA mobile", 1),
            new BankEntry("com.bca.sakuku", "Sakuku", 2),
            new BankEntry("id.co.bcadigital.blu", "blu by BCA Digital", 1),
            new BankEntry("com.jago.digitalBanking", "Bank Jago", 1),
            new BankEntry("id.bmri.livin", "Livin' by Mandiri", 1),
            new BankEntry("com.bankmandiri.mandirionline", "Mandiri Online", 1),
            new BankEntry("id.co.bri.brimo", "BRImo", 1),
            new BankEntry("id.bni.wondr", "wondr by BNI", 1),
            new BankEntry("src.com.bni", "BNI Mobile Banking", 1),
            new BankEntry("id.co.seabank.app", "SeaBank", 1),
            new BankEntry("id.co.bankbsi.superapp", "BYOND by BSI", 1),
            new BankEntry("com.bsm.activity2", "BSI Mobile", 1),
            new BankEntry("com.bnc.finance", "neobank (BNC)", 1),
            new BankEntry("com.btpn.dc", "Jenius", 1),
            new BankEntry("id.co.cimbniaga.mobile.android", "OCTO Mobile", 1),
            new BankEntry("net.permatabank.permatamobilex", "PermataME", 1),
            new BankEntry("id.co.bankfama.android", "Superbank", 1),
            new BankEntry("id.co.superbank.mobile", "Superbank", 1),
            new BankEntry("id.co.banksaqu", "Bank Saqu", 1),
            new BankEntry("com.allobank.allobank", "Allo Bank", 1),
            new BankEntry("com.ocbcnisp.onemobileapp", "OCBC mobile", 1),
            new BankEntry("id.co.btn.mobilebanking.android", "bale by BTN", 1),
            new BankEntry("id.co.linebank", "LINE Bank", 1),
            new BankEntry("id.krom.app", "Krom Bank", 1),
            new BankEntry("com.bankraya.apps", "Raya", 1),
            new BankEntry("id.co.bankbjb.digi", "DIGI bank bjb", 1),
            new BankEntry("com.dwidasa.bjbs.mb.android", "Mobile Maslahah", 1),
            new BankEntry("id.co.bankjatim.jconnect", "JConnect Mobile", 1),
            new BankEntry("com.jakone.mobile", "JakOne Mobile", 1),
            new BankEntry("com.dbank.pro", "D-Bank PRO", 1),
            new BankEntry("com.bankmega.msmile", "M-Smile", 1),
            new BankEntry("id.co.bankmuamalat.din", "Muamalat DIN", 1),
            new BankEntry("com.noble.bsim", "SimobiPlus", 1),
            new BankEntry("com.maybank.m2u.id", "M2U ID", 1),
            new BankEntry("com.dbs.id.dbsdigibank", "digibank by DBS", 1),
            new BankEntry("com.uob.id.digitalbank", "UOB TMRW", 1),
            new BankEntry("id.nobubank.nobunop", "NobuNEO", 1),
            new BankEntry("com.mncbank.motionbanking", "MotionBank", 1),
            // E-Wallets & Transfer (walletIndex = 2)
            new BankEntry("com.gojek.gopay", "GoPay", 2),
            new BankEntry("com.gojek.app", "Gojek", 2),
            new BankEntry("com.shopeepay.id", "ShopeePay", 2),
            new BankEntry("com.shopee.id", "Shopee", 2),
            new BankEntry("id.dana", "DANA", 2),
            new BankEntry("ovo.id", "OVO", 2),
            new BankEntry("com.telkom.mwallet", "LinkAja", 2),
            new BankEntry("id.flip", "Flip", 2),
            new BankEntry("id.isaku.app", "i.saku", 2),
            new BankEntry("com.astrapay.android", "AstraPay", 2),
            new BankEntry("com.dokuwallet.android", "DOKU", 2),
            new BankEntry("id.motionpay.app", "MotionPay", 2),
            new BankEntry("com.finaccel.android", "Kredivo", 2),
            new BankEntry("io.silvrr.installment", "Akulaku", 2),
            // Investment (walletIndex = 3)
            new BankEntry("com.bibit.bibitid", "Bibit", 3),
            new BankEntry("com.bareksa.app", "Bareksa", 3),
            new BankEntry("ajaib.co.id", "Ajaib", 3),
            new BankEntry("com.stockbit.android", "Stockbit", 3),
            new BankEntry("com.pluang.android", "Pluang", 3),
            new BankEntry("com.pintu.crypto", "Pintu", 3),
    };

    private SakuBankDetector() {}

    private static BankEntry findCatalogEntry(String pkg) {
        if (pkg == null) {
            return null;
        }
        for (BankEntry e : CATALOG) {
            if (e.pkg.equals(pkg)) {
                return e;
            }
        }
        return null;
    }

    private static boolean hasWord(String text, String word) {
        int idx = text.indexOf(word);
        while (idx >= 0) {
            boolean startOk = idx == 0 || !Character.isLetterOrDigit(text.charAt(idx - 1));
            int end = idx + word.length();
            boolean endOk = end == text.length() || !Character.isLetterOrDigit(text.charAt(end));
            if (startOk && endOk) {
                return true;
            }
            idx = text.indexOf(word, idx + 1);
        }
        return false;
    }

    /**
     * Classifies dynamically discovered launcher apps as Indonesian bank (1), e-wallet (2),
     * investment (3), or returns 0 if not a financial app.
     */
    private static int classifyDynamicFinancialApp(String pkg, String label) {
        String p = pkg == null ? "" : pkg.toLowerCase(Locale.ROOT);
        String l = label == null ? "" : label.toLowerCase(Locale.ROOT);
        String both = (p + " " + l).trim();
        if (both.isEmpty()) {
            return 0;
        }
        // Ignore games, utilities, keyboards, and wallpaper false positives.
        String[] noise = new String[] {
                "game", "simulator", "puzzle", "quiz", "wallpaper", "sticker", "keyboard", "camera"
        };
        for (String n : noise) {
            if (hasWord(both, n)) {
                return 0;
            }
        }
        // Investment apps (3)
        String[] investWords = new String[] {
                "bibit", "bareksa", "ajaib", "stockbit", "pluang", "pintu", "indodax",
                "reku", "nanovest", "tokocrypto", "makmur", "tanamduit", "ipot"
        };
        for (String w : investWords) {
            if (hasWord(both, w) || p.contains("." + w)) {
                return 3;
            }
        }
        // E-Wallets & Transfer (2)
        String[] walletWords = new String[] {
                "gopay", "gojek", "shopeepay", "shopee", "dana", "ovo", "linkaja",
                "flip", "sakuku", "astrapay", "doku", "motionpay", "isaku", "i.saku",
                "qris", "kredivo", "akulaku", "kaspro", "paytren", "virgo"
        };
        for (String w : walletWords) {
            if (hasWord(l, w) || p.contains(w)) {
                return 2;
            }
        }
        // Indonesian Banks & Digital Banks (1)
        String[] bankKeywords = new String[] {
                "mybca", "bca mobile", "klikbca", "bank jago", "jago", "livin",
                "mandiri", "brimo", "bri mobile", "wondr", "bni mobile", "seabank",
                "byond", "bsi mobile", "neobank", "bnc", "jenius", "octo mobile",
                "cimb", "permatame", "permata", "superbank", "bank saqu", "allobank",
                "allo bank", "ocbc", "bale by btn", "btn mobile", "line bank", "krom",
                "bank raya", "m-smile", "d-bank", "danamon", "panin", "simobi",
                "sinarmas", "muamalat", "jconnect", "jakone", "maybank", "m2u",
                "tmrw", "digibank", "nobu", "motionbank", "amar bank", "hibank",
                "blu"
        };
        for (String k : bankKeywords) {
            if (hasWord(l, k) || hasWord(p, k)) {
                return 1;
            }
        }
        if (hasWord(l, "bank") || hasWord(l, "mbanking") || hasWord(l, "m-banking")) {
            return 1;
        }
        return 0;
    }

    private static List<DiscoveredApp> discoverInstalledFinancialApps(Context ctx) {
        List<DiscoveredApp> result = new ArrayList<>();
        Set<String> seen = new HashSet<>();
        PackageManager pm = ctx.getPackageManager();
        String selfPkg = ctx.getPackageName();

        // 1. Check explicit catalog packages directly.
        for (BankEntry entry : CATALOG) {
            if (seen.contains(entry.pkg) || entry.pkg.equals(selfPkg)) {
                continue;
            }
            if (isPackageInstalled(pm, entry.pkg)) {
                seen.add(entry.pkg);
                result.add(new DiscoveredApp(entry.pkg, resolveAppName(pm, entry.pkg, entry.fallbackName), entry.walletIndex));
            }
        }

        // 2. Scan launchable activities declared via <queries><intent>MAIN+LAUNCHER</intent>
        // so cloned/rebranded/regional bank & e-wallet apps are still discovered dynamically.
        try {
            Intent launcherIntent = new Intent(Intent.ACTION_MAIN);
            launcherIntent.addCategory(Intent.CATEGORY_LAUNCHER);
            List<ResolveInfo> resolved = pm.queryIntentActivities(launcherIntent, 0);
            if (resolved != null) {
                for (ResolveInfo ri : resolved) {
                    if (ri == null || ri.activityInfo == null) {
                        continue;
                    }
                    String pkg = ri.activityInfo.packageName;
                    if (pkg == null || pkg.isEmpty() || pkg.equals(selfPkg) || seen.contains(pkg)) {
                        continue;
                    }
                    CharSequence cs = ri.loadLabel(pm);
                    String label = cs != null ? cs.toString().trim() : "";
                    if (label.isEmpty() || label.equals(pkg)) {
                        label = resolveAppName(pm, pkg, pkg);
                    }
                    int walletIdx = classifyDynamicFinancialApp(pkg, label);
                    if (walletIdx > 0) {
                        seen.add(pkg);
                        result.add(new DiscoveredApp(pkg, label, walletIdx));
                    }
                }
            }
        } catch (Throwable ignored) {
        }

        return result;
    }

    public static boolean isNotificationAccessGranted(Context ctx) {
        try {
            String enabled = Settings.Secure.getString(
                    ctx.getContentResolver(), "enabled_notification_listeners");
            if (enabled == null || enabled.isEmpty()) {
                return false;
            }
            ComponentName cn = new ComponentName(ctx, SakuNotificationService.class);
            String full = cn.flattenToString();
            String shortName = cn.flattenToShortString();
            String[] parts = enabled.split(":");
            for (String p : parts) {
                String trimmed = p.trim();
                if (trimmed.equals(full) || trimmed.equals(shortName)) {
                    return true;
                }
            }
        } catch (Throwable ignored) {
        }
        return false;
    }

    public static synchronized boolean isMasterEnabled(Context ctx) {
        SharedPreferences prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        return prefs.getBoolean(KEY_MASTER, true);
    }

    public static synchronized void setMasterEnabled(Context ctx, boolean enabled) {
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .edit()
                .putBoolean(KEY_MASTER, enabled)
                .apply();
    }

    private static Set<String> loadDisabledPackages(SharedPreferences prefs) {
        Set<String> set = new HashSet<>();
        String raw = prefs.getString(KEY_DISABLED, "[]");
        try {
            JSONArray arr = new JSONArray(raw);
            for (int i = 0; i < arr.length(); i++) {
                String pkg = arr.optString(i, "");
                if (!pkg.isEmpty()) {
                    set.add(pkg);
                }
            }
        } catch (Exception ignored) {
        }
        return set;
    }

    private static void saveDisabledPackages(SharedPreferences prefs, Set<String> disabled) {
        JSONArray arr = new JSONArray();
        for (String pkg : disabled) {
            arr.put(pkg);
        }
        prefs.edit().putString(KEY_DISABLED, arr.toString()).apply();
    }

    public static synchronized void togglePackage(Context ctx, String pkg) {
        if (pkg == null || pkg.isEmpty()) {
            return;
        }
        SharedPreferences prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        Set<String> disabled = loadDisabledPackages(prefs);
        if (disabled.contains(pkg)) {
            disabled.remove(pkg);
        } else {
            disabled.add(pkg);
        }
        saveDisabledPackages(prefs, disabled);
    }

    public static synchronized void setAllInstalledPackages(Context ctx, boolean enabled) {
        SharedPreferences prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        Set<String> disabled = new HashSet<>();
        if (!enabled) {
            for (DiscoveredApp app : discoverInstalledFinancialApps(ctx)) {
                disabled.add(app.pkg);
            }
        }
        saveDisabledPackages(prefs, disabled);
    }

    private static boolean isPackageInstalled(PackageManager pm, String pkg) {
        try {
            pm.getPackageInfo(pkg, 0);
            return true;
        } catch (PackageManager.NameNotFoundException e) {
            return false;
        } catch (Throwable t) {
            try {
                pm.getApplicationInfo(pkg, 0);
                return true;
            } catch (Throwable ignored) {
                return false;
            }
        }
    }

    private static String resolveAppName(PackageManager pm, String pkg, String fallbackName) {
        try {
            ApplicationInfo info = pm.getApplicationInfo(pkg, 0);
            CharSequence label = pm.getApplicationLabel(info);
            if (label != null) {
                String s = label.toString().trim();
                if (!s.isEmpty() && !s.equals(pkg)) {
                    return s;
                }
            }
        } catch (Throwable ignored) {
        }
        return fallbackName;
    }

    private static JSONArray loadPendingArray(SharedPreferences prefs) {
        String raw = prefs.getString(KEY_PENDING, "[]");
        try {
            return new JSONArray(raw);
        } catch (Exception e) {
            return new JSONArray();
        }
    }

    private static void savePendingArray(SharedPreferences prefs, JSONArray arr) {
        prefs.edit().putString(KEY_PENDING, arr.toString()).apply();
    }

    private static boolean containsOtpOrSecretKeyword(String lowerText) {
        String[] blocked = new String[] {
                "otp", "kode rahasia", "kode verifikasi", "verification code",
                "jangan berikan", "jangan bagikan", "kata sandi", "password",
                "passcode", "kode pin", "pin anda", "kode keamanan",
                "berlaku selama", "cashback s.d", "diskon s.d", "flash sale", "voucher"
        };
        for (String k : blocked) {
            if (lowerText.contains(k)) {
                return true;
            }
        }
        return false;
    }

    private static String sanitizeClip(String raw, int maxLen) {
        if (raw == null) {
            return "";
        }
        String collapsed = raw.replace('\r', ' ').replace('\n', ' ').trim().replaceAll("\\s{2,}", " ");
        String redacted = ACCOUNT_REDACT.matcher(collapsed).replaceAll("••••");
        if (redacted.length() > maxLen) {
            return redacted.substring(0, maxLen).trim();
        }
        return redacted;
    }

    public static synchronized void onNotificationPosted(
            Context ctx,
            String pkg,
            String title,
            String text,
            String bigText,
            long postTimeMs) {
        if (ctx == null || pkg == null || pkg.equals(ctx.getPackageName()) || !isMasterEnabled(ctx)) {
            return;
        }
        SharedPreferences prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        Set<String> disabled = loadDisabledPackages(prefs);
        if (disabled.contains(pkg)) {
            return;
        }

        PackageManager pm = ctx.getPackageManager();
        BankEntry entry = findCatalogEntry(pkg);
        int walletIndex;
        String appName;
        if (entry != null) {
            walletIndex = entry.walletIndex;
            appName = resolveAppName(pm, pkg, entry.fallbackName);
        } else {
            String dynLabel = resolveAppName(pm, pkg, "");
            int dynWallet = classifyDynamicFinancialApp(pkg, dynLabel);
            if (dynWallet == 0) {
                return;
            }
            walletIndex = dynWallet;
            appName = dynLabel.isEmpty() ? pkg : dynLabel;
        }

        String bestBody = (bigText != null && !bigText.trim().isEmpty())
                ? bigText.trim()
                : (text != null ? text.trim() : "");
        String safeTitle = title != null ? title.trim() : "";
        String combined = (safeTitle + " " + bestBody).trim();
        if (combined.isEmpty()) {
            return;
        }

        String lower = combined.toLowerCase(Locale.ROOT);
        // Never persist OTP/secret notifications to disk.
        if (containsOtpOrSecretKeyword(lower)) {
            return;
        }
        if (!lower.contains("rp") && !lower.contains("idr")) {
            return;
        }

        String sig = pkg + "|" + combined;
        String lastSig = prefs.getString(KEY_LAST_SIG, "");
        long lastTs = prefs.getLong(KEY_LAST_TS, 0L);
        if (sig.equals(lastSig) && Math.abs(postTimeMs - lastTs) < 10_000L) {
            return;
        }
        prefs.edit().putString(KEY_LAST_SIG, sig).putLong(KEY_LAST_TS, postTimeMs).apply();

        enqueueItem(
                prefs,
                pkg,
                appName,
                walletIndex,
                sanitizeClip(safeTitle, 60),
                sanitizeClip(bestBody, 140),
                postTimeMs);

        SakuActivity.notifyAutoDetectChangedFromBackground();
    }

    private static void enqueueItem(
            SharedPreferences prefs,
            String pkg,
            String appName,
            int walletIndex,
            String cleanTitle,
            String cleanBody,
            long postTimeMs) {
        try {
            JSONArray current = loadPendingArray(prefs);
            JSONArray next = new JSONArray();
            JSONObject item = new JSONObject();
            item.put("id", postTimeMs + "-" + SEQ.getAndIncrement());
            item.put("pkg", pkg);
            item.put("app_name", appName);
            item.put("wallet_index", walletIndex);
            item.put("title", cleanTitle);
            item.put("body", cleanBody);
            item.put("ts_secs", Math.max(0L, postTimeMs / 1000L));
            next.put(item);

            int keep = Math.min(current.length(), MAX_PENDING - 1);
            for (int i = 0; i < keep; i++) {
                next.put(current.get(i));
            }
            savePendingArray(prefs, next);
        } catch (Exception ignored) {
        }
    }

    public static synchronized void simulateSampleNotification(Context ctx) {
        if (ctx == null) {
            return;
        }
        SharedPreferences prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        Set<String> disabled = loadDisabledPackages(prefs);

        String pickedPkg = CATALOG[0].pkg;
        String pickedName = CATALOG[0].fallbackName;
        int pickedWallet = CATALOG[0].walletIndex;
        for (DiscoveredApp app : discoverInstalledFinancialApps(ctx)) {
            if (!disabled.contains(app.pkg)) {
                pickedPkg = app.pkg;
                pickedName = app.name;
                pickedWallet = app.walletIndex;
                break;
            }
        }
        long nowMs = System.currentTimeMillis();
        enqueueItem(
                prefs,
                pickedPkg,
                pickedName,
                pickedWallet,
                "Transfer Masuk Berhasil",
                "Transfer masuk Rp 150.000 dari Tabungan Gaji ke rekening •••• diterima.",
                nowMs);
        SakuActivity.notifyAutoDetectChangedFromBackground();
    }

    public static synchronized void dismissPendingById(Context ctx, String id) {
        if (ctx == null || id == null || id.isEmpty()) {
            return;
        }
        SharedPreferences prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        JSONArray current = loadPendingArray(prefs);
        JSONArray next = new JSONArray();
        for (int i = 0; i < current.length(); i++) {
            JSONObject obj = current.optJSONObject(i);
            if (obj != null && !id.equals(obj.optString("id", ""))) {
                next.put(obj);
            }
        }
        savePendingArray(prefs, next);
    }

    public static synchronized String buildSnapshotJson(Context ctx) {
        JSONObject root = new JSONObject();
        try {
            SharedPreferences prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
            Set<String> disabled = loadDisabledPackages(prefs);

            JSONArray installed = new JSONArray();
            for (DiscoveredApp app : discoverInstalledFinancialApps(ctx)) {
                JSONObject appObj = new JSONObject();
                appObj.put("pkg", app.pkg);
                appObj.put("name", app.name);
                appObj.put("wallet_index", app.walletIndex);
                appObj.put("checked", !disabled.contains(app.pkg));
                installed.put(appObj);
            }

            root.put("permission_granted", isNotificationAccessGranted(ctx));
            root.put("master_enabled", isMasterEnabled(ctx));
            root.put("installed_apps", installed);
            root.put("pending_raw", loadPendingArray(prefs));
        } catch (Exception ignored) {
        }
        return root.toString();
    }
}
