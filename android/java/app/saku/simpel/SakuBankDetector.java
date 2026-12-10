package app.saku.simpel;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.drawable.Icon;
import android.os.Build;
import android.provider.Settings;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.AtomicReference;
import java.util.regex.Pattern;
import org.json.JSONArray;
import org.json.JSONObject;

public final class SakuBankDetector {
    public static final String ACTION_DISMISS_TX = "app.saku.simpel.ACTION_DISMISS_TX";
    public static final String ACTION_RECORD_TX = "app.saku.simpel.ACTION_RECORD_TX";
    public static final String EXTRA_NOTIF_TX_ID = "saku_notif_tx_id";
    public static final String EXTRA_NOTIF_ID = "saku_notif_id";

    private static final String PREFS = "saku_autodetect";
    private static final String KEY_MASTER = "master_enabled";
    private static final String KEY_DISABLED = "disabled_pkgs_json";
    private static final String KEY_PENDING = "pending_queue_json";
    private static final String KEY_SCHEMA_VER = "queue_schema_v";
    private static final String KEY_LAST_SIG = "last_sig";
    private static final String KEY_LAST_TS = "last_ts_ms";
    private static final String KEY_NOTIF_SEQ = "notif_seq";
    private static final int CURRENT_QUEUE_SCHEMA = 2;
    private static final int MAX_PENDING = 25;
    private static final long MIN_RUPIAH = 1_000L;
    private static final long MAX_RUPIAH = 1_000_000_000_000_000L;
    private static final long PAIR_WINDOW_MS = 90_000L;
    private static final String CHANNEL_ID = "saku_tx_detect_v1";

    private static final AtomicLong SEQ = new AtomicLong(1L);
    private static final AtomicReference<String> PENDING_OPEN_TX_ID = new AtomicReference<>("");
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

    private static final class BrandMatch {
        final String key;
        final String label;
        final boolean isSourceRef;

        BrandMatch(String key, String label, boolean isSourceRef) {
            this.key = key;
            this.label = label;
            this.isSourceRef = isSourceRef;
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

    public static void setPendingOpenTxId(String txId) {
        if (txId != null && !txId.trim().isEmpty()) {
            PENDING_OPEN_TX_ID.set(txId.trim());
        }
    }

    public static void ackPendingOpenTxId(String txId) {
        if (txId == null || txId.isEmpty()) {
            return;
        }
        PENDING_OPEN_TX_ID.compareAndSet(txId, "");
    }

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

    private static int classifyDynamicFinancialApp(String pkg, String label) {
        String p = pkg == null ? "" : pkg.toLowerCase(Locale.ROOT);
        String l = label == null ? "" : label.toLowerCase(Locale.ROOT);
        String both = (p + " " + l).trim();
        if (both.isEmpty()) {
            return 0;
        }
        String[] noise = new String[] {
                "game", "simulator", "puzzle", "quiz", "wallpaper", "sticker", "keyboard", "camera"
        };
        for (String n : noise) {
            if (hasWord(both, n)) {
                return 0;
            }
        }
        String[] investWords = new String[] {
                "bibit", "bareksa", "ajaib", "stockbit", "pluang", "pintu", "indodax",
                "reku", "nanovest", "tokocrypto", "makmur", "tanamduit", "ipot"
        };
        for (String w : investWords) {
            if (hasWord(both, w) || p.contains("." + w)) {
                return 3;
            }
        }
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

        for (BankEntry entry : CATALOG) {
            if (seen.contains(entry.pkg) || entry.pkg.equals(selfPkg)) {
                continue;
            }
            if (isPackageInstalled(pm, entry.pkg)) {
                seen.add(entry.pkg);
                result.add(new DiscoveredApp(entry.pkg, resolveAppName(pm, entry.pkg, entry.fallbackName), entry.walletIndex));
            }
        }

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

    public static boolean isPostNotificationsGranted(Context ctx) {
        if (ctx == null) {
            return false;
        }
        try {
            if (Build.VERSION.SDK_INT >= 33) {
                if (ctx.checkSelfPermission("android.permission.POST_NOTIFICATIONS")
                        != PackageManager.PERMISSION_GRANTED) {
                    return false;
                }
            }
            NotificationManager nm = (NotificationManager) ctx.getSystemService(Context.NOTIFICATION_SERVICE);
            return nm == null || nm.areNotificationsEnabled();
        } catch (Throwable ignored) {
            return true;
        }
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

    private static void ensureQueueSchema(SharedPreferences prefs) {
        if (prefs.getInt(KEY_SCHEMA_VER, 0) < CURRENT_QUEUE_SCHEMA) {
            prefs.edit()
                    .putInt(KEY_SCHEMA_VER, CURRENT_QUEUE_SCHEMA)
                    .putString(KEY_PENDING, "[]")
                    .putString(KEY_LAST_SIG, "")
                    .putLong(KEY_LAST_TS, 0L)
                    .apply();
        }
    }

    private static JSONArray loadPendingArray(SharedPreferences prefs) {
        ensureQueueSchema(prefs);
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

    private static int nextNotifId(SharedPreferences prefs) {
        int cur = prefs.getInt(KEY_NOTIF_SEQ, 41_000);
        int next = (cur >= 49_999 || cur < 41_000) ? 41_000 : cur + 1;
        prefs.edit().putInt(KEY_NOTIF_SEQ, next).apply();
        return cur;
    }

    private static boolean containsBlockedNoise(String lowerText) {
        String[] blocked = new String[] {
                "otp", "kode rahasia", "kode verifikasi", "verification code",
                "jangan berikan", "jangan bagikan", "kata sandi", "password",
                "passcode", "kode pin", "pin anda", "kode keamanan", "cvv",
                "berlaku selama", "promo", "diskon", "cashback", "voucher",
                "kupon", "gratis ongkir", "flash sale", "klaim", "hadiah",
                "reward", "koin", "tukar poin", "poinku", "check-in", "checkin",
                "shopee live", "live sale", "live streaming", "keranjang",
                "checkout", "pesanan", "paket", "kurir", "sedang dikirim",
                "pengiriman barang", "no. resi", "pinjaman", "paylater",
                "spaylater", "gopaylater", "dana cicil", "ajukan", "limit hingga",
                "limit kredit", "aktivasi", "aktifkan", "cicilan mulai",
                "bunga rendah", "hingga rp", "s.d ", "s/d ", "s.d.",
                "sampai dengan", "belum dibayar", "menunggu pembayaran",
                "segera bayar", "batas pembayaran", "jatuh tempo",
                "jangan lupa bayar", "virtual account dibuat", "kode bayar",
                "kode pembayaran", "gagal", "dibatalkan", "tidak berhasil",
                "ditolak", "kedaluwarsa", "expired"
        };
        for (String k : blocked) {
            if (lowerText.contains(k)) {
                return true;
            }
        }
        return false;
    }

    private static boolean hasCompletedTransactionCue(String lowerText) {
        String[] completed = new String[] {
                "berhasil", "sukses", "successful", "telah diterima", "diterima",
                "uang masuk", "dana masuk", "saldo masuk", "transfer masuk",
                "kiriman uang", "kamu menerima", "anda menerima", "terima uang",
                "terima saldo", "telah dikirim", "terkirim", "telah dibayar",
                "pembayaran qris", "mutasi", "kredit", "debit", "dikredit",
                "didebet", "didebit", "cr ", "db ", "pencairan"
        };
        for (String k : completed) {
            if (lowerText.contains(k)) {
                return true;
            }
        }
        return false;
    }

    private static boolean isIncomingTransaction(String lowerText) {
        String[] inCues = new String[] {
                "masuk", "diterima", "menerima", "terima saldo", "terima uang",
                "top up berhasil", "top-up berhasil", "isi saldo", "kiriman",
                "kredit", "dikredit", "cr ", "pencairan", "bunga"
        };
        String[] outCues = new String[] {
                "pembayaran", "bayar ", "qris", "berhasil dikirim", "transfer keluar",
                "tarik tunai", "debit", "didebet", "didebit", "db ", "tagihan"
        };
        boolean hasIn = false;
        for (String c : inCues) {
            if (lowerText.contains(c)) {
                hasIn = true;
                break;
            }
        }
        boolean hasOut = false;
        for (String c : outCues) {
            if (lowerText.contains(c)) {
                hasOut = true;
                break;
            }
        }
        return hasIn && !hasOut;
    }

    private static long parseIdrToken(String token) {
        if (token == null || token.isEmpty()) {
            return -1L;
        }
        int end = token.length();
        while (end > 0) {
            char c = token.charAt(end - 1);
            if (c == '-' || c == '.' || c == ',') {
                end--;
            } else {
                break;
            }
        }
        String trimmed = token.substring(0, end);
        if (trimmed.isEmpty()) {
            return -1L;
        }
        String withoutCents = trimmed;
        int len = trimmed.length();
        if (len >= 4) {
            char sep = trimmed.charAt(len - 3);
            if ((sep == ',' || sep == '.')
                    && Character.isDigit(trimmed.charAt(len - 2))
                    && Character.isDigit(trimmed.charAt(len - 1))
                    && Character.isDigit(trimmed.charAt(len - 4))) {
                withoutCents = trimmed.substring(0, len - 3);
            }
        }
        StringBuilder digits = new StringBuilder();
        for (int i = 0; i < withoutCents.length(); i++) {
            char c = withoutCents.charAt(i);
            if (Character.isDigit(c)) {
                digits.append(c);
            }
        }
        if (digits.length() == 0 || digits.length() > 15) {
            return -1L;
        }
        try {
            long val = Long.parseLong(digits.toString());
            if (val >= MIN_RUPIAH && val <= MAX_RUPIAH) {
                return val;
            }
        } catch (NumberFormatException ignored) {
        }
        return -1L;
    }

    private static long extractIdrAmount(String text) {
        if (text == null || text.isEmpty()) {
            return -1L;
        }
        int len = text.length();
        int i = 0;
        while (i < len) {
            int matchedLen = 0;
            if (i + 3 <= len && text.regionMatches(true, i, "idr", 0, 3)) {
                matchedLen = 3;
            } else if (i + 2 <= len && text.regionMatches(true, i, "rp", 0, 2)) {
                matchedLen = 2;
            }
            if (matchedLen > 0 && (i == 0 || !Character.isLetter(text.charAt(i - 1)))) {
                int j = i + matchedLen;
                if (j < len && text.charAt(j) == '.') {
                    j++;
                }
                while (j < len && (text.charAt(j) == ' ' || text.charAt(j) == '+' || text.charAt(j) == '-')) {
                    j++;
                }
                int start = j;
                while (j < len) {
                    char c = text.charAt(j);
                    if (Character.isDigit(c) || c == '.' || c == ',' || c == '-') {
                        if (c == '-' && (j == start || text.charAt(j - 1) != ',')) {
                            break;
                        }
                        j++;
                    } else {
                        break;
                    }
                }
                if (j > start) {
                    long parsed = parseIdrToken(text.substring(start, j));
                    if (parsed >= MIN_RUPIAH) {
                        return parsed;
                    }
                }
                i += matchedLen;
                continue;
            }
            i++;
        }
        return -1L;
    }

    private static String institutionKeyFor(String pkg, String appName) {
        String both = ((pkg == null ? "" : pkg) + " " + (appName == null ? "" : appName))
                .toLowerCase(Locale.ROOT);
        if (both.contains("shopeepay") || both.contains("shopee")) return "shopeepay";
        if (both.contains("gopay") || both.contains("gojek")) return "gopay";
        if (both.contains("dana")) return "dana";
        if (both.contains("ovo")) return "ovo";
        if (both.contains("linkaja")) return "linkaja";
        if (both.contains("flip")) return "flip";
        if (both.contains("astrapay")) return "astrapay";
        if (both.contains("doku")) return "doku";
        if (both.contains("isaku") || both.contains("i.saku")) return "isaku";
        if (both.contains("blu") || both.contains("bcadigital") || both.contains("bca digital")) return "blu";
        if (both.contains("sakuku")) return "sakuku";
        if (both.contains("bca")) return "bca";
        if (both.contains("jago")) return "jago";
        if (both.contains("livin") || both.contains("mandiri")) return "mandiri";
        if (both.contains("brimo") || both.contains("bri")) return "bri";
        if (both.contains("wondr") || both.contains("bni")) return "bni";
        if (both.contains("seabank")) return "seabank";
        if (both.contains("byond") || both.contains("bsi")) return "bsi";
        if (both.contains("bnc") || both.contains("neobank")) return "bnc";
        if (both.contains("jenius")) return "jenius";
        if (both.contains("cimb") || both.contains("octo")) return "cimb";
        if (both.contains("permata")) return "permata";
        if (both.contains("superbank")) return "superbank";
        if (both.contains("saqu")) return "saqu";
        if (both.contains("allo")) return "allobank";
        if (both.contains("ocbc")) return "ocbc";
        if (both.contains("btn") || both.contains("bale")) return "btn";
        if (both.contains("bibit")) return "bibit";
        if (both.contains("bareksa")) return "bareksa";
        if (both.contains("ajaib")) return "ajaib";
        if (both.contains("stockbit")) return "stockbit";
        if (both.contains("pluang")) return "pluang";
        return "";
    }

    private static BrandMatch detectCounterpartyBrand(String rawText, String lowerText, String sourceKey) {
        if (!"dana".equals(sourceKey)) {
            boolean mentionsDana = hasWord(rawText, "DANA");
            if (!mentionsDana) {
                String[] danaPhrases = new String[] {
                        "ke dana", "top up dana", "top-up dana", "topup dana",
                        "saldo dana", "akun dana", "dompet dana", "via dana", "dari dana"
                };
                for (String p : danaPhrases) {
                    if (hasWord(lowerText, p)) {
                        mentionsDana = true;
                        break;
                    }
                }
            }
            if (mentionsDana) {
                boolean isSource = hasWord(lowerText, "dari dana")
                        || hasWord(lowerText, "via dana")
                        || hasWord(lowerText, "from dana");
                return new BrandMatch("dana", "DANA", isSource);
            }
        }

        String[][] brands = new String[][] {
                { "shopeepay", "ShopeePay", "shopeepay" },
                { "gopay", "GoPay", "gopay" },
                { "ovo", "OVO", "ovo" },
                { "linkaja", "LinkAja", "linkaja" },
                { "seabank", "SeaBank", "seabank" },
                { "bank jago", "Bank Jago", "jago" },
                { "jago", "Bank Jago", "jago" },
                { "bca digital", "blu", "blu" },
                { "blu", "blu", "blu" },
                { "sakuku", "Sakuku", "sakuku" },
                { "mybca", "myBCA", "bca" },
                { "bca mobile", "BCA", "bca" },
                { "klikbca", "BCA", "bca" },
                { "bca", "BCA", "bca" },
                { "livin", "Mandiri", "mandiri" },
                { "mandiri", "Mandiri", "mandiri" },
                { "brimo", "BRI", "bri" },
                { "bri", "BRI", "bri" },
                { "wondr", "BNI", "bni" },
                { "bni", "BNI", "bni" },
                { "byond", "BSI", "bsi" },
                { "bsi", "BSI", "bsi" },
                { "neobank", "neobank", "bnc" },
                { "jenius", "Jenius", "jenius" },
                { "octo mobile", "CIMB Niaga", "cimb" },
                { "cimb", "CIMB Niaga", "cimb" },
                { "permatame", "PermataBank", "permata" },
                { "permata", "PermataBank", "permata" },
                { "superbank", "Superbank", "superbank" },
                { "bank saqu", "Bank Saqu", "saqu" },
                { "allo bank", "Allo Bank", "allobank" },
                { "allobank", "Allo Bank", "allobank" },
                { "ocbc", "OCBC", "ocbc" },
                { "flip", "Flip", "flip" },
                { "astrapay", "AstraPay", "astrapay" },
                { "doku", "DOKU", "doku" },
                { "isaku", "i.saku", "isaku" },
                { "bibit", "Bibit", "bibit" },
                { "bareksa", "Bareksa", "bareksa" },
                { "stockbit", "Stockbit", "stockbit" },
                { "pluang", "Pluang", "pluang" }
        };

        for (String[] row : brands) {
            String kw = row[0];
            String display = row[1];
            String key = row[2];
            if (key.equals(sourceKey)) {
                continue;
            }
            if (hasWord(lowerText, kw)) {
                boolean isSource = hasWord(lowerText, "dari " + kw)
                        || hasWord(lowerText, "via " + kw)
                        || hasWord(lowerText, "from " + kw);
                return new BrandMatch(key, display, isSource);
            }
        }
        return null;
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

    public static String formatRupiah(long value) {
        String digits = Long.toString(Math.max(0L, value));
        StringBuilder formatted = new StringBuilder();
        int len = digits.length();
        for (int i = 0; i < len; i++) {
            if (i > 0 && (len - i) % 3 == 0) {
                formatted.append('.');
            }
            formatted.append(digits.charAt(i));
        }
        return "Rp " + formatted;
    }

    public static void cancelSystemNotification(Context ctx, int notifId) {
        if (ctx == null || notifId == 0) {
            return;
        }
        try {
            NotificationManager nm = (NotificationManager) ctx.getSystemService(Context.NOTIFICATION_SERVICE);
            if (nm != null) {
                nm.cancel(notifId);
            }
        } catch (Throwable ignored) {
        }
    }

    private static void ensureNotificationChannel(NotificationManager nm) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && nm != null) {
            NotificationChannel existing = nm.getNotificationChannel(CHANNEL_ID);
            if (existing == null) {
                NotificationChannel ch = new NotificationChannel(
                        CHANNEL_ID,
                        "Deteksi Transaksi Bank & E-Wallet",
                        NotificationManager.IMPORTANCE_HIGH);
                ch.setDescription("Menampilkan konfirmasi transaksi & pindah saldo bank secara cepat");
                ch.enableVibration(true);
                nm.createNotificationChannel(ch);
            }
        }
    }

    private static void postSystemNotification(
            Context ctx,
            int notifId,
            String txId,
            String txKind,
            String sourceApp,
            String targetApp,
            long amount,
            long postTimeMs) {
        postSystemNotification(ctx, notifId, txId, txKind, sourceApp, targetApp, amount, postTimeMs, "");
    }

    private static void postSystemNotification(
            Context ctx,
            int notifId,
            String txId,
            String txKind,
            String sourceApp,
            String targetApp,
            long amount,
            long postTimeMs,
            String transactionDetail) {
        if (ctx == null || !isPostNotificationsGranted(ctx)) {
            return;
        }
        try {
            NotificationManager nm = (NotificationManager) ctx.getSystemService(Context.NOTIFICATION_SERVICE);
            if (nm == null) {
                return;
            }
            ensureNotificationChannel(nm);

            String title;
            String body;
            String primaryLabel;
            String formattedAmt = formatRupiah(amount);
            if ("transfer".equals(txKind) && targetApp != null && !targetApp.isEmpty()) {
                title = "\u2194 Pindah Saldo Terdeteksi";
                body = formattedAmt + " \u00B7 " + sourceApp + " \u2192 " + targetApp;
                primaryLabel = "\u2713 Catat Pindah Saldo";
            } else if ("deposit".equals(txKind)) {
                title = "\u2193 Dana Masuk Terdeteksi";
                body = formattedAmt + " \u00B7 " + sourceApp;
                primaryLabel = "\u2713 Setor ke Saku";
            } else {
                title = "\u2191 Pengeluaran Terdeteksi";
                body = formattedAmt + " \u00B7 " + sourceApp;
                primaryLabel = "\u2713 Catat Pengeluaran";
            }

            Intent launchIntent = new Intent(ctx, SakuActivity.class);
            launchIntent.setAction(ACTION_RECORD_TX);
            launchIntent.addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP
                    | Intent.FLAG_ACTIVITY_CLEAR_TOP
                    | Intent.FLAG_ACTIVITY_NEW_TASK);
            launchIntent.putExtra(EXTRA_NOTIF_TX_ID, txId);
            launchIntent.putExtra(EXTRA_NOTIF_ID, notifId);
            PendingIntent recordPi = PendingIntent.getActivity(
                    ctx,
                    notifId,
                    launchIntent,
                    PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);

            Intent dismissIntent = new Intent(ctx, SakuNotifActionReceiver.class);
            dismissIntent.setAction(ACTION_DISMISS_TX);
            dismissIntent.putExtra(EXTRA_NOTIF_TX_ID, txId);
            dismissIntent.putExtra(EXTRA_NOTIF_ID, notifId);
            PendingIntent dismissPi = PendingIntent.getBroadcast(
                    ctx,
                    notifId + 100_000,
                    dismissIntent,
                    PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);

            Notification.Builder builder = (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O)
                    ? new Notification.Builder(ctx, CHANNEL_ID)
                    : new Notification.Builder(ctx);

            builder.setSmallIcon(R.drawable.ic_stat_saku)
                    .setContentTitle(title)
                    .setContentText(body)
                    .setColor(0xFFD98A3C)
                    .setWhen(postTimeMs > 0L ? postTimeMs : System.currentTimeMillis())
                    .setShowWhen(true)
                    .setAutoCancel(true)
                    .setOnlyAlertOnce(false)
                    .setVisibility(Notification.VISIBILITY_PRIVATE)
                    .setContentIntent(recordPi);

            if (transactionDetail != null && !transactionDetail.trim().isEmpty()) {
                String detail = transactionDetail.trim();
                if (detail.length() > 180) {
                    detail = detail.substring(0, 180) + "…";
                }
                builder.setStyle(new Notification.BigTextStyle()
                        .bigText(body + "\nCatatan transaksi: " + detail));
            }

            Bitmap large = BitmapFactory.decodeResource(ctx.getResources(), R.mipmap.ic_launcher);
            if (large != null) {
                builder.setLargeIcon(large);
            }

            builder.addAction(new Notification.Action.Builder((Icon) null, primaryLabel, recordPi).build());
            builder.addAction(new Notification.Action.Builder((Icon) null, "Abaikan", dismissPi).build());

            nm.notify(notifId, builder.build());
        } catch (Throwable ignored) {
        }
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
        String combined = (safeTitle + " " + bestBody).replace('\r', ' ').replace('\n', ' ')
                .trim().replaceAll("\\s{2,}", " ");
        if (combined.isEmpty()) {
            return;
        }

        String lower = combined.toLowerCase(Locale.ROOT);
        if (containsBlockedNoise(lower)) {
            return;
        }
        if (!hasCompletedTransactionCue(lower)) {
            return;
        }
        long amount = extractIdrAmount(combined);
        if (amount < MIN_RUPIAH) {
            return;
        }

        String sig = pkg + "|" + combined;
        String lastSig = prefs.getString(KEY_LAST_SIG, "");
        long lastTs = prefs.getLong(KEY_LAST_TS, 0L);
        if (sig.equals(lastSig) && Math.abs(postTimeMs - lastTs) < 10_000L) {
            return;
        }
        prefs.edit().putString(KEY_LAST_SIG, sig).putLong(KEY_LAST_TS, postTimeMs).apply();

        boolean isIncoming = isIncomingTransaction(lower);
        String txKind = isIncoming ? "deposit" : "expense";
        String sourceApp = appName;
        String targetApp = "";

        String srcKey = institutionKeyFor(pkg, appName);
        BrandMatch counterparty = detectCounterpartyBrand(combined, lower, srcKey);
        if (counterparty != null) {
            if (counterparty.isSourceRef && isIncoming) {
                sourceApp = counterparty.label;
                targetApp = appName;
                txKind = "transfer";
            } else {
                sourceApp = appName;
                targetApp = counterparty.label;
                txKind = "transfer";
            }
        }

        String cleanTitle = sanitizeClip(safeTitle, 60);
        String cleanBody = sanitizeClip(bestBody, 140);

        try {
            JSONArray current = loadPendingArray(prefs);
            // Cross-app 90-second correlation: merge App A outgoing + App B incoming into one transfer.
            for (int i = 0; i < current.length(); i++) {
                JSONObject existing = current.optJSONObject(i);
                if (existing == null) {
                    continue;
                }
                long exAmount = existing.optLong("amount", 0L);
                long exTsMs = existing.optLong("ts_ms", existing.optLong("ts_secs", 0L) * 1000L);
                String exPkg = existing.optString("pkg", "");
                String exKind = existing.optString("tx_kind", "");
                if (exAmount == amount && Math.abs(postTimeMs - exTsMs) <= PAIR_WINDOW_MS && !pkg.equals(exPkg)) {
                    String exId = existing.optString("id", "");
                    int exNotifId = existing.optInt("notif_id", 0);
                    String exAppName = existing.optString("app_name", "");
                    if ("transfer".equals(exKind)) {
                        // Already recorded as a transfer from the companion app; refine target label if needed.
                        String exTarget = existing.optString("target_app", "");
                        if (isIncoming && !appName.isEmpty() && !appName.equals(exTarget)) {
                            existing.put("target_app", appName);
                            savePendingArray(prefs, current);
                            postSystemNotification(ctx, exNotifId, exId, "transfer",
                                    exAppName, appName, amount, postTimeMs);
                            SakuActivity.notifyAutoDetectChangedFromBackground();
                        }
                        return;
                    }
                    if ("expense".equals(exKind) && isIncoming) {
                        existing.put("tx_kind", "transfer");
                        existing.put("app_name", exAppName);
                        existing.put("target_app", appName);
                        existing.put("ts_ms", postTimeMs);
                        existing.put("ts_secs", Math.max(0L, postTimeMs / 1000L));
                        savePendingArray(prefs, current);
                        postSystemNotification(ctx, exNotifId, exId, "transfer",
                                exAppName, appName, amount, postTimeMs);
                        SakuActivity.notifyAutoDetectChangedFromBackground();
                        return;
                    }
                    if ("deposit".equals(exKind) && !isIncoming) {
                        existing.put("tx_kind", "transfer");
                        existing.put("app_name", appName);
                        existing.put("target_app", exAppName);
                        existing.put("pkg", pkg);
                        existing.put("wallet_index", walletIndex);
                        existing.put("ts_ms", postTimeMs);
                        existing.put("ts_secs", Math.max(0L, postTimeMs / 1000L));
                        savePendingArray(prefs, current);
                        postSystemNotification(ctx, exNotifId, exId, "transfer",
                                appName, exAppName, amount, postTimeMs);
                        SakuActivity.notifyAutoDetectChangedFromBackground();
                        return;
                    }
                }
            }

            int notifId = nextNotifId(prefs);
            String txId = postTimeMs + "-" + SEQ.getAndIncrement();
            JSONObject item = buildQueueObject(
                    txId, notifId, pkg, sourceApp, targetApp, walletIndex,
                    amount, txKind, cleanTitle, cleanBody, postTimeMs);
            prependAndSave(prefs, current, item);
            String transactionDetail = (cleanTitle + " · " + cleanBody).trim();
            postSystemNotification(ctx, notifId, txId, txKind, sourceApp, targetApp, amount, postTimeMs, transactionDetail);
        } catch (Exception ignored) {
        }

        SakuActivity.notifyAutoDetectChangedFromBackground();
    }

    private static JSONObject buildQueueObject(
            String txId,
            int notifId,
            String pkg,
            String appName,
            String targetApp,
            int walletIndex,
            long amount,
            String txKind,
            String cleanTitle,
            String cleanBody,
            long postTimeMs) throws Exception {
        JSONObject item = new JSONObject();
        item.put("id", txId);
        item.put("notif_id", notifId);
        item.put("pkg", pkg);
        item.put("app_name", appName);
        item.put("target_app", targetApp == null ? "" : targetApp);
        item.put("wallet_index", walletIndex);
        item.put("amount", amount);
        item.put("tx_kind", txKind);
        item.put("title", cleanTitle);
        item.put("body", cleanBody);
        item.put("ts_ms", postTimeMs);
        item.put("ts_secs", Math.max(0L, postTimeMs / 1000L));
        return item;
    }

    private static void prependAndSave(SharedPreferences prefs, JSONArray current, JSONObject item) throws Exception {
        JSONArray next = new JSONArray();
        next.put(item);
        int keep = Math.min(current.length(), MAX_PENDING - 1);
        for (int i = 0; i < keep; i++) {
            next.put(current.get(i));
        }
        savePendingArray(prefs, next);
    }

    public static synchronized void simulateSampleNotification(Context ctx) {
        if (ctx == null) {
            return;
        }
        SharedPreferences prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        Set<String> disabled = loadDisabledPackages(prefs);

        String srcPkg = CATALOG[0].pkg;
        String srcName = CATALOG[0].fallbackName;
        int srcWallet = CATALOG[0].walletIndex;
        String dstName = "";
        for (DiscoveredApp app : discoverInstalledFinancialApps(ctx)) {
            if (disabled.contains(app.pkg)) {
                continue;
            }
            if (dstName.isEmpty() && srcName.equals(CATALOG[0].fallbackName) && !app.pkg.equals(srcPkg)) {
                srcPkg = app.pkg;
                srcName = app.name;
                srcWallet = app.walletIndex;
            } else if (dstName.isEmpty() && !app.pkg.equals(srcPkg)) {
                dstName = app.name;
                break;
            }
        }
        if (dstName.isEmpty()) {
            dstName = "DANA".equals(srcName) ? "myBCA" : "DANA";
        }
        long nowMs = System.currentTimeMillis();
        long simAmount = 600_000L;
        int notifId = nextNotifId(prefs);
        String txId = nowMs + "-" + SEQ.getAndIncrement();
        try {
            JSONArray current = loadPendingArray(prefs);
            JSONObject item = buildQueueObject(
                    txId,
                    notifId,
                    srcPkg,
                    srcName,
                    dstName,
                    srcWallet,
                    simAmount,
                    "transfer",
                    "Top Up " + dstName + " Berhasil",
                    "Top up " + dstName + " Rp 600.000 dari " + srcName + " berhasil.",
                    nowMs);
            prependAndSave(prefs, current, item);
            postSystemNotification(ctx, notifId, txId, "transfer", srcName, dstName, simAmount, nowMs);
        } catch (Exception ignored) {
        }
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
            if (obj == null) {
                continue;
            }
            if (id.equals(obj.optString("id", ""))) {
                cancelSystemNotification(ctx, obj.optInt("notif_id", 0));
            } else {
                next.put(obj);
            }
        }
        savePendingArray(prefs, next);
    }

    public static synchronized void clearAllPending(Context ctx) {
        if (ctx == null) {
            return;
        }
        SharedPreferences prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        ensureQueueSchema(prefs);
        savePendingArray(prefs, new JSONArray());
        try {
            NotificationManager nm = (NotificationManager) ctx.getSystemService(Context.NOTIFICATION_SERVICE);
            if (nm != null) {
                nm.cancelAll();
            }
        } catch (Throwable ignored) {
        }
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
            root.put("post_notif_granted", isPostNotificationsGranted(ctx));
            root.put("open_tx_id", PENDING_OPEN_TX_ID.get());
            root.put("installed_apps", installed);
            root.put("pending_raw", loadPendingArray(prefs));
        } catch (Exception ignored) {
        }
        return root.toString();
    }
}
