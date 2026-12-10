use crate::security::{
    PBKDF2_ITERATIONS, chacha20_poly1305_decrypt, chacha20_poly1305_encrypt, derive_vault_keys,
    escape_csv_cell, generate_nonce, generate_salt, hex_decode, hex_encode,
    is_safe_backup_filename, lockout_duration_secs, sanitize_text, set_owner_only_permissions,
    validate_pin_format, verify_legacy_v3_pin, verify_pin_with_iterations, zeroize_bytes,
};
use chrono::{DateTime, Datelike, Duration, Local, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub const CATEGORY_ICONS: [&str; 12] = [
    "🌻", "✈️", "🏠", "🚗", "🎓", "💻", "📱", "🎁", "💍", "🏥", "🛍️", "🐾",
];

pub const MAX_RUPIAH: u64 = 1_000_000_000_000_000;
pub const MAX_BACKUP_BYTES: u64 = 5 * 1024 * 1024;
pub const MAX_APP_WALLETS: usize = 3;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WalletKind {
    #[default]
    Cash,
    Bank,
    EWallet,
    Investment,
}

impl WalletKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cash => "Tunai",
            Self::Bank => "Bank",
            Self::EWallet => "E-Wallet",
            Self::Investment => "Investasi",
        }
    }

    pub fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::Bank,
            2 => Self::EWallet,
            3 => Self::Investment,
            _ => Self::Cash,
        }
    }

    pub fn to_index(self) -> i32 {
        match self {
            Self::Cash => 0,
            Self::Bank => 1,
            Self::EWallet => 2,
            Self::Investment => 3,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WalletRole {
    Savings,
    #[default]
    General,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletAccount {
    #[serde(default)]
    pub id: u64,
    #[serde(default = "default_general_wallet_name")]
    pub name: String,
    #[serde(default)]
    pub role: WalletRole,
    #[serde(default)]
    pub card_template: u8,
    #[serde(default)]
    pub card_image_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletLedgerEntry {
    #[serde(default)]
    pub id: u64,
    #[serde(default)]
    pub wallet_id: u64,
    #[serde(default)]
    pub amount: u64,
    #[serde(default)]
    pub is_income: bool,
    #[serde(default)]
    pub note: String,
    #[serde(default = "default_wallet_category")]
    pub category: String,
    #[serde(default)]
    pub created_at: u64,
}

fn default_general_wallet_name() -> String {
    "Dompet Harian".to_owned()
}

fn default_wallet_category() -> String {
    "Lainnya".to_owned()
}

fn sanitize_wallet_category(category: &str) -> String {
    const CATEGORIES: [&str; 8] = [
        "Makanan",
        "Transportasi",
        "Belanja",
        "Tagihan",
        "Kesehatan",
        "Hiburan",
        "Pendidikan",
        "Lainnya",
    ];
    let category = sanitize_text(category, 20);
    CATEGORIES
        .iter()
        .find(|known| known.eq_ignore_ascii_case(&category))
        .copied()
        .unwrap_or("Lainnya")
        .to_owned()
}

fn default_savings_wallet_name() -> String {
    "Dompet Tabungan".to_owned()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecurrenceFreq {
    Daily,
    #[default]
    Weekly,
    Monthly,
}

impl RecurrenceFreq {
    pub fn label(self) -> &'static str {
        match self {
            Self::Daily => "Harian",
            Self::Weekly => "Mingguan",
            Self::Monthly => "Bulanan",
        }
    }

    pub fn interval_secs(self) -> u64 {
        match self {
            Self::Daily => 86_400,
            Self::Weekly => 7 * 86_400,
            Self::Monthly => 30 * 86_400,
        }
    }

    pub fn from_index(idx: i32) -> Self {
        match idx {
            0 => Self::Daily,
            2 => Self::Monthly,
            _ => Self::Weekly,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecurringPlan {
    #[serde(default)]
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub goal_id: u64,
    pub amount: u64,
    #[serde(default)]
    pub wallet: WalletKind,
    #[serde(default)]
    pub freq: RecurrenceFreq,
    #[serde(default)]
    pub next_due_at: u64,
    #[serde(default = "default_true")]
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Goal {
    #[serde(default)]
    pub id: u64,
    pub name: String,
    pub icon: String,
    pub target: u64,
    pub saved: u64,
    #[serde(default)]
    pub accent_index: u8,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub deadline_at: Option<u64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    #[default]
    Deposit,
    Expense,
    Transfer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    #[serde(default)]
    pub id: u64,
    pub goal_name: String,
    #[serde(default)]
    pub goal_id: u64,
    #[serde(default)]
    pub target_goal_id: Option<u64>,
    #[serde(default)]
    pub target_goal_name: String,
    pub amount: u64,
    pub created_at: u64,
    #[serde(default = "default_saving_icon")]
    pub icon: String,
    #[serde(default)]
    pub kind: EntryKind,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub wallet: WalletKind,
}

fn default_true() -> bool {
    true
}

fn default_saving_icon() -> String {
    "🌻".to_owned()
}

fn default_profile_name() -> String {
    "Agil".to_owned()
}

fn default_daily_mission() -> u64 {
    10_000
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SavingsChallenge {
    #[serde(default)]
    pub mode: u8, // 0: 7 Hari Bertahap, 1: 14 Hari Koin Rutin, 2: 30 Hari Disiplin
    #[serde(default)]
    pub completed_steps: u32,
    #[serde(default)]
    pub goal_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportOutcome {
    Imported { goals: usize, entries: usize },
    NeedsBackupPin,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RawNotificationEvent {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub pkg: String,
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub wallet_index: i32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub ts_secs: u64,
    #[serde(default)]
    pub amount: u64,
    #[serde(default)]
    pub tx_kind: String,
    #[serde(default)]
    pub target_app: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstalledBankAppDto {
    #[serde(default)]
    pub pkg: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub wallet_index: i32,
    #[serde(default)]
    pub checked: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AutoDetectSnapshotDto {
    #[serde(default)]
    pub permission_granted: bool,
    #[serde(default = "default_true")]
    pub master_enabled: bool,
    #[serde(default = "default_true")]
    pub post_notif_granted: bool,
    #[serde(default)]
    pub open_tx_id: String,
    #[serde(default)]
    pub installed_apps: Vec<InstalledBankAppDto>,
    #[serde(default)]
    pub pending_raw: Vec<RawNotificationEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBankTx {
    pub id: String,
    pub app_name: String,
    pub target_app: String,
    pub wallet: WalletKind,
    pub amount: u64,
    pub is_incoming: bool,
    pub is_transfer: bool,
    pub summary: String,
    pub ts_secs: u64,
}

impl ParsedBankTx {
    pub fn route_label(&self) -> String {
        if self.is_transfer && !self.target_app.trim().is_empty() {
            format!("{} → {}", self.app_name, self.target_app.trim())
        } else {
            self.app_name.clone()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavingsData {
    pub goals: Vec<Goal>,
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub recurring_plans: Vec<RecurringPlan>,
    #[serde(default)]
    pub challenge: SavingsChallenge,
    #[serde(default = "default_profile_name")]
    pub profile_name: String,
    #[serde(default = "default_true")]
    pub animations_enabled: bool,
    #[serde(default)]
    pub performance_tier: Option<u8>,
    #[serde(default)]
    pub dark_mode: bool,
    #[serde(default)]
    pub theme_index: u8,
    #[serde(default = "default_daily_mission")]
    pub daily_mission_target: u64,
    #[serde(default)]
    pub hide_balances: bool,
    #[serde(default)]
    pub avatar_index: u8,
    #[serde(default)]
    pub default_wallet: WalletKind,
    #[serde(default)]
    pub wallet_accounts: Vec<WalletAccount>,
    #[serde(default)]
    pub wallet_entries: Vec<WalletLedgerEntry>,
    #[serde(default)]
    pub pin_salt: String,
    #[serde(default)]
    pub pin_hash: String,
    #[serde(default)]
    pub pin_failed_attempts: u32,
    #[serde(default)]
    pub pin_lockout_until: u64,
    #[serde(default)]
    pub next_id: u64,
}

impl Default for SavingsData {
    fn default() -> Self {
        Self {
            goals: Vec::new(),
            entries: Vec::new(),
            recurring_plans: Vec::new(),
            challenge: SavingsChallenge::default(),
            profile_name: default_profile_name(),
            animations_enabled: true,
            performance_tier: Some(2),
            dark_mode: false,
            theme_index: 0,
            daily_mission_target: default_daily_mission(),
            hide_balances: false,
            avatar_index: 0,
            default_wallet: WalletKind::Cash,
            wallet_accounts: vec![
                WalletAccount {
                    id: 1,
                    name: default_savings_wallet_name(),
                    role: WalletRole::Savings,
                    card_template: 0,
                    card_image_path: String::new(),
                },
                WalletAccount {
                    id: 2,
                    name: default_general_wallet_name(),
                    role: WalletRole::General,
                    card_template: 1,
                    card_image_path: String::new(),
                },
            ],
            wallet_entries: Vec::new(),
            pin_salt: String::new(),
            pin_hash: String::new(),
            pin_failed_attempts: 0,
            pin_lockout_until: 0,
            next_id: 3,
        }
    }
}

impl SavingsData {
    pub fn alloc_id(&mut self) -> u64 {
        if self.next_id == 0 {
            self.next_id = 1;
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    pub fn effective_performance_tier(&self) -> u8 {
        self.performance_tier
            .unwrap_or(if self.animations_enabled { 1 } else { 0 })
            .min(2)
    }

    pub fn has_pin(&self) -> bool {
        !self.pin_salt.is_empty() && !self.pin_hash.is_empty()
    }

    /// Ensures every goal, entry, and recurring plan has valid unique IDs and sanitized fields.
    pub fn normalize_ids(&mut self) {
        let max_goal = self.goals.iter().map(|g| g.id).max().unwrap_or(0);
        let max_entry = self.entries.iter().map(|e| e.id).max().unwrap_or(0);
        let max_plan = self.recurring_plans.iter().map(|p| p.id).max().unwrap_or(0);
        let max_wallet = self.wallet_accounts.iter().map(|w| w.id).max().unwrap_or(0);
        let max_wallet_entry = self.wallet_entries.iter().map(|e| e.id).max().unwrap_or(0);
        let mut next = self
            .next_id
            .max(
                max_goal
                    .max(max_entry)
                    .max(max_plan)
                    .max(max_wallet)
                    .max(max_wallet_entry)
                    .saturating_add(1),
            )
            .max(1);

        let mut seen_goal_ids = HashSet::new();
        for goal in &mut self.goals {
            if goal.id == 0 || !seen_goal_ids.insert(goal.id) {
                goal.id = next;
                seen_goal_ids.insert(goal.id);
                next = next.saturating_add(1);
            }
            goal.name = sanitize_text(&goal.name, 40);
            if goal.name.is_empty() {
                goal.name = "Target Tabungan".to_owned();
            }
            goal.target = goal.target.min(MAX_RUPIAH).max(1);
            goal.saved = goal.saved.min(MAX_RUPIAH);
            goal.accent_index %= 6;
        }

        let name_to_id: HashMap<String, u64> =
            self.goals.iter().map(|g| (g.name.clone(), g.id)).collect();

        let mut seen_entry_ids = HashSet::new();
        for entry in &mut self.entries {
            if entry.id == 0 || !seen_entry_ids.insert(entry.id) {
                entry.id = next;
                seen_entry_ids.insert(entry.id);
                next = next.saturating_add(1);
            }
            entry.goal_name = sanitize_text(&entry.goal_name, 40);
            entry.target_goal_name = sanitize_text(&entry.target_goal_name, 40);
            entry.note = sanitize_text(&entry.note, 80);
            entry.amount = entry.amount.min(MAX_RUPIAH);

            if entry.goal_id == 0
                && let Some(&gid) = name_to_id.get(&entry.goal_name)
            {
                entry.goal_id = gid;
            }
            if entry.kind == EntryKind::Transfer
                && entry.target_goal_id.is_none()
                && !entry.target_goal_name.is_empty()
                && let Some(&tid) = name_to_id.get(&entry.target_goal_name)
            {
                entry.target_goal_id = Some(tid);
            }
        }

        let mut seen_plan_ids = HashSet::new();
        for plan in &mut self.recurring_plans {
            if plan.id == 0 || !seen_plan_ids.insert(plan.id) {
                plan.id = next;
                seen_plan_ids.insert(plan.id);
                next = next.saturating_add(1);
            }
            plan.name = sanitize_text(&plan.name, 40);
            if plan.name.is_empty() {
                plan.name = "Nabung Rutin".to_owned();
            }
            plan.amount = plan.amount.min(MAX_RUPIAH).max(1);
        }

        let mut seen_wallet_ids = HashSet::new();
        let mut has_savings_wallet = false;
        for wallet in &mut self.wallet_accounts {
            if wallet.id == 0 || !seen_wallet_ids.insert(wallet.id) {
                wallet.id = next;
                seen_wallet_ids.insert(wallet.id);
                next = next.saturating_add(1);
            }
            wallet.name = sanitize_text(&wallet.name, 24);
            wallet.card_template %= 6;
            wallet.card_image_path = sanitize_text(&wallet.card_image_path, 260);
            match wallet.role {
                WalletRole::Savings if !has_savings_wallet => {
                    has_savings_wallet = true;
                    if wallet.name.is_empty() {
                        wallet.name = default_savings_wallet_name();
                    }
                }
                WalletRole::Savings => {
                    wallet.role = WalletRole::General;
                    if wallet.name.is_empty() {
                        wallet.name = default_general_wallet_name();
                    }
                }
                WalletRole::General if wallet.name.is_empty() => {
                    wallet.name = default_general_wallet_name();
                }
                WalletRole::General => {}
            }
        }
        if !has_savings_wallet {
            self.wallet_accounts.insert(
                0,
                WalletAccount {
                    id: next,
                    name: default_savings_wallet_name(),
                    role: WalletRole::Savings,
                    card_template: 0,
                    card_image_path: String::new(),
                },
            );
            seen_wallet_ids.insert(next);
            next = next.saturating_add(1);
        }
        if !self
            .wallet_accounts
            .iter()
            .any(|wallet| wallet.role == WalletRole::General)
        {
            self.wallet_accounts.push(WalletAccount {
                id: next,
                name: default_general_wallet_name(),
                role: WalletRole::General,
                card_template: 1,
                card_image_path: String::new(),
            });
            seen_wallet_ids.insert(next);
            next = next.saturating_add(1);
        }

        let fallback_wallet_id = self
            .wallet_accounts
            .iter()
            .find(|wallet| wallet.role == WalletRole::General)
            .map(|wallet| wallet.id)
            .unwrap_or(0);
        let general_wallet_ids: HashSet<u64> = self
            .wallet_accounts
            .iter()
            .filter(|wallet| wallet.role == WalletRole::General)
            .map(|wallet| wallet.id)
            .collect();
        let mut seen_wallet_entry_ids = HashSet::new();
        for entry in &mut self.wallet_entries {
            if entry.id == 0 || !seen_wallet_entry_ids.insert(entry.id) {
                entry.id = next;
                seen_wallet_entry_ids.insert(entry.id);
                next = next.saturating_add(1);
            }
            entry.amount = entry.amount.min(MAX_RUPIAH);
            entry.note = sanitize_text(&entry.note, 80);
            entry.category = sanitize_wallet_category(&entry.category);
            if !general_wallet_ids.contains(&entry.wallet_id) {
                entry.wallet_id = fallback_wallet_id;
            }
        }

        self.profile_name = sanitize_text(&self.profile_name, 24);
        if self.profile_name.is_empty() {
            self.profile_name = default_profile_name();
        }
        self.theme_index %= 4;
        self.avatar_index %= 6;
        if self.performance_tier.is_none() {
            self.performance_tier = Some(if self.animations_enabled { 2 } else { 0 });
        } else if let Some(t) = self.performance_tier {
            self.performance_tier = Some(t.min(2));
        }
        self.animations_enabled = self.effective_performance_tier() > 0;
        if self.daily_mission_target == 0 {
            self.daily_mission_target = default_daily_mission();
        } else {
            self.daily_mission_target = self.daily_mission_target.min(MAX_RUPIAH);
        }
        self.challenge.mode %= 3;
        let (_, total_steps, _) = challenge_spec(self.challenge.mode);
        self.challenge.completed_steps = self.challenge.completed_steps.min(total_steps);
        self.next_id = next;
    }
}

#[derive(Debug, Clone)]
pub struct BackupFileInfo {
    pub filename: String,
    pub modified_secs: u64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VaultEnvelope {
    pub saku_vault_version: u8,
    pub kdf: String,
    pub kdf_iters: u32,
    pub cipher: String,
    pub salt_hex: String,
    pub nonce_hex: String,
    pub ciphertext_hex: String,
    pub tag_hex: String,
    #[serde(default)]
    pub profile_hint: String,
    #[serde(default)]
    pub dark_mode: bool,
    #[serde(default)]
    pub theme_index: u8,
    #[serde(default)]
    pub pin_failed_attempts: u32,
    #[serde(default)]
    pub pin_lockout_until: u64,
}

enum ParsedDiskFile {
    Vault(VaultEnvelope),
    Plain(SavingsData),
}

pub struct Store {
    pub path: PathBuf,
    pub data: SavingsData,
    vault_key: Option<[u8; 32]>,
    vault_salt_hex: String,
    vault_kdf_iters: u32,
    vault_locked: bool,
    locked_envelope: Option<VaultEnvelope>,
    legacy_pin_locked: bool,
    legacy_data: Option<SavingsData>,
}

impl Drop for Store {
    fn drop(&mut self) {
        if let Some(ref mut vk) = self.vault_key {
            zeroize_bytes(vk);
        }
    }
}

fn vault_aad(salt_hex: &str, kdf_iters: u32) -> Vec<u8> {
    format!("saku-vault-v1|{salt_hex}|{kdf_iters}").into_bytes()
}

fn scrubbed_shell_from_envelope(env: &VaultEnvelope) -> SavingsData {
    SavingsData {
        profile_name: if env.profile_hint.trim().is_empty() {
            "Agil".to_owned()
        } else {
            env.profile_hint.clone()
        },
        dark_mode: env.dark_mode,
        theme_index: env.theme_index.min(3),
        pin_salt: env.salt_hex.clone(),
        pin_failed_attempts: env.pin_failed_attempts,
        pin_lockout_until: env.pin_lockout_until,
        ..SavingsData::default()
    }
}

fn scrubbed_shell_from_legacy(legacy: &SavingsData) -> SavingsData {
    SavingsData {
        profile_name: legacy.profile_name.clone(),
        dark_mode: legacy.dark_mode,
        theme_index: legacy.theme_index.min(3),
        animations_enabled: legacy.animations_enabled,
        performance_tier: legacy.performance_tier,
        pin_salt: legacy.pin_salt.clone(),
        pin_failed_attempts: legacy.pin_failed_attempts,
        pin_lockout_until: legacy.pin_lockout_until,
        ..SavingsData::default()
    }
}

fn try_parse_disk_file(path: &Path) -> Option<ParsedDiskFile> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_BACKUP_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if let Ok(env) = serde_json::from_slice::<VaultEnvelope>(&bytes)
        && env.saku_vault_version == 1
        && env.cipher == "chacha20-poly1305"
    {
        return Some(ParsedDiskFile::Vault(env));
    }
    serde_json::from_slice::<SavingsData>(&bytes)
        .ok()
        .map(ParsedDiskFile::Plain)
}

fn write_secure_file(path: &Path, bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let mut file = fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    set_owner_only_permissions(path, false);
    Ok(())
}

impl Store {
    fn from_parsed(path: PathBuf, parsed: ParsedDiskFile) -> Self {
        match parsed {
            ParsedDiskFile::Vault(env) => {
                let shell = scrubbed_shell_from_envelope(&env);
                let salt_hex = env.salt_hex.clone();
                let iters = env.kdf_iters.max(1);
                Self {
                    path,
                    data: shell,
                    vault_key: None,
                    vault_salt_hex: salt_hex,
                    vault_kdf_iters: iters,
                    vault_locked: true,
                    locked_envelope: Some(env),
                    legacy_pin_locked: false,
                    legacy_data: None,
                }
            }
            ParsedDiskFile::Plain(mut data) => {
                data.normalize_ids();
                if data.has_pin() {
                    let shell = scrubbed_shell_from_legacy(&data);
                    let salt_hex = data.pin_salt.clone();
                    Self {
                        path,
                        data: shell,
                        vault_key: None,
                        vault_salt_hex: salt_hex,
                        vault_kdf_iters: PBKDF2_ITERATIONS,
                        vault_locked: true,
                        locked_envelope: None,
                        legacy_pin_locked: true,
                        legacy_data: Some(data),
                    }
                } else {
                    Self {
                        path,
                        data,
                        vault_key: None,
                        vault_salt_hex: String::new(),
                        vault_kdf_iters: PBKDF2_ITERATIONS,
                        vault_locked: false,
                        locked_envelope: None,
                        legacy_pin_locked: false,
                        legacy_data: None,
                    }
                }
            }
        }
    }

    pub fn load(path: PathBuf) -> (Self, bool) {
        if let Some(parsed) = try_parse_disk_file(&path) {
            return (Self::from_parsed(path, parsed), false);
        }

        let mut recovered = false;
        let bak_path = path.with_extension("json.bak");
        let parsed = if path.exists() {
            let corrupt_name = format!(
                "{}.corrupt-{}",
                path.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("savings.json"),
                now_seconds()
            );
            let corrupt_path = path.with_file_name(corrupt_name);
            let _ = fs::rename(&path, &corrupt_path);

            if let Some(bak_parsed) = try_parse_disk_file(&bak_path) {
                recovered = true;
                bak_parsed
            } else {
                ParsedDiskFile::Plain(SavingsData::default())
            }
        } else if let Some(bak_parsed) = try_parse_disk_file(&bak_path) {
            recovered = true;
            bak_parsed
        } else {
            ParsedDiskFile::Plain(SavingsData::default())
        };

        (Self::from_parsed(path, parsed), recovered)
    }

    pub fn is_pin_enabled(&self) -> bool {
        self.vault_locked || self.vault_key.is_some() || self.data.has_pin()
    }

    pub fn is_vault_locked(&self) -> bool {
        self.vault_locked
    }

    fn build_envelope_with_key(
        &self,
        vk: &[u8; 32],
    ) -> Result<VaultEnvelope, Box<dyn std::error::Error>> {
        let mut pt = serde_json::to_vec(&self.data)?;
        let nonce = generate_nonce();
        let aad = vault_aad(&self.vault_salt_hex, self.vault_kdf_iters);
        let (ct, tag) = chacha20_poly1305_encrypt(vk, &nonce, &aad, &pt);
        zeroize_bytes(&mut pt);
        Ok(VaultEnvelope {
            saku_vault_version: 1,
            kdf: "pbkdf2-hmac-sha256".to_owned(),
            kdf_iters: self.vault_kdf_iters,
            cipher: "chacha20-poly1305".to_owned(),
            salt_hex: self.vault_salt_hex.clone(),
            nonce_hex: hex_encode(&nonce),
            ciphertext_hex: hex_encode(&ct),
            tag_hex: hex_encode(&tag),
            profile_hint: self.data.profile_name.clone(),
            dark_mode: self.data.dark_mode,
            theme_index: self.data.theme_index,
            pin_failed_attempts: self.data.pin_failed_attempts,
            pin_lockout_until: self.data.pin_lockout_until,
        })
    }

    fn serialize_for_storage(&self) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        if self.vault_locked {
            if let Some(env) = &self.locked_envelope {
                let mut updated = env.clone();
                updated.pin_failed_attempts = self.data.pin_failed_attempts;
                updated.pin_lockout_until = self.data.pin_lockout_until;
                return Ok(serde_json::to_vec_pretty(&updated)?);
            }
            if let Some(legacy) = &self.legacy_data {
                let mut updated = legacy.clone();
                updated.pin_failed_attempts = self.data.pin_failed_attempts;
                updated.pin_lockout_until = self.data.pin_lockout_until;
                return Ok(serde_json::to_vec_pretty(&updated)?);
            }
        }
        if let Some(vk) = &self.vault_key {
            let env = self.build_envelope_with_key(vk)?;
            return Ok(serde_json::to_vec_pretty(&env)?);
        }
        Ok(serde_json::to_vec_pretty(&self.data)?)
    }

    pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
            set_owner_only_permissions(parent, true);
        }
        let mut bytes = self.serialize_for_storage()?;
        let tmp_path = self.path.with_extension("json.tmp");
        let bak_path = self.path.with_extension("json.bak");

        write_secure_file(&tmp_path, &bytes)?;

        if self.path.exists()
            && let Ok(existing) = fs::read(&self.path)
            && !existing.is_empty()
        {
            let _ = write_secure_file(&bak_path, &existing);
        }

        if fs::rename(&tmp_path, &self.path).is_err() {
            let _ = fs::remove_file(&self.path);
            if fs::rename(&tmp_path, &self.path).is_err() {
                write_secure_file(&self.path, &bytes)?;
                let _ = fs::remove_file(&tmp_path);
            }
        }
        zeroize_bytes(&mut bytes);
        Ok(())
    }

    pub fn enable_or_change_pin(
        &mut self,
        current_pin: Option<&str>,
        new_pin: &str,
    ) -> Result<(), &'static str> {
        if self.vault_locked {
            return Err("Buka brankas dengan PIN terlebih dahulu.");
        }
        if self.is_pin_enabled() {
            let cur = current_pin.unwrap_or("");
            let matches_current =
                self.vault_key.as_ref().is_some_and(|_| {
                    if let Some(mut derived) = verify_pin_with_iterations(
                        cur,
                        &self.vault_salt_hex,
                        &self.data.pin_hash,
                        self.vault_kdf_iters,
                    ) {
                        zeroize_bytes(&mut derived);
                        true
                    } else {
                        false
                    }
                }) || verify_legacy_v3_pin(cur, &self.data.pin_salt, &self.data.pin_hash);
            if !matches_current {
                return Err("PIN saat ini salah.");
            }
        }

        validate_pin_format(new_pin)?;
        let salt = generate_salt();
        let salt_hex = hex_encode(&salt);
        let (vault_key, verify_hash) = derive_vault_keys(new_pin, &salt, PBKDF2_ITERATIONS);

        let prev_data = self.data.clone();
        let prev_vk = self.vault_key;
        let prev_salt_hex = self.vault_salt_hex.clone();
        let prev_iters = self.vault_kdf_iters;

        self.data.pin_salt = salt_hex.clone();
        self.data.pin_hash = hex_encode(&verify_hash);
        self.data.pin_failed_attempts = 0;
        self.data.pin_lockout_until = 0;
        self.vault_key = Some(vault_key);
        self.vault_salt_hex = salt_hex;
        self.vault_kdf_iters = PBKDF2_ITERATIONS;
        self.vault_locked = false;
        self.locked_envelope = None;
        self.legacy_pin_locked = false;
        self.legacy_data = None;

        if self.save().is_err() {
            self.data = prev_data;
            self.vault_key = prev_vk;
            self.vault_salt_hex = prev_salt_hex;
            self.vault_kdf_iters = prev_iters;
            return Err("Gagal menyimpan brankas terenkripsi.");
        }
        if let Some(mut old_vk) = prev_vk {
            zeroize_bytes(&mut old_vk);
        }
        Ok(())
    }

    pub fn disable_pin(&mut self, current_pin: &str) -> Result<(), &'static str> {
        if self.vault_locked {
            return Err("Buka brankas dengan PIN terlebih dahulu.");
        }
        if !self.is_pin_enabled() {
            return Ok(());
        }
        let matches_current = if let Some(mut vk) = verify_pin_with_iterations(
            current_pin,
            &self.vault_salt_hex,
            &self.data.pin_hash,
            self.vault_kdf_iters,
        ) {
            zeroize_bytes(&mut vk);
            true
        } else {
            verify_legacy_v3_pin(current_pin, &self.data.pin_salt, &self.data.pin_hash)
        };
        if !matches_current {
            return Err("Masukkan PIN saat ini untuk menonaktifkan kunci.");
        }

        let prev_data = self.data.clone();
        let prev_vk = self.vault_key.take();
        self.data.pin_salt.clear();
        self.data.pin_hash.clear();
        self.data.pin_failed_attempts = 0;
        self.data.pin_lockout_until = 0;
        self.vault_salt_hex.clear();
        self.vault_locked = false;
        self.locked_envelope = None;
        self.legacy_pin_locked = false;
        self.legacy_data = None;

        if self.save().is_err() {
            self.data = prev_data;
            self.vault_key = prev_vk;
            return Err("Gagal menonaktifkan kunci PIN.");
        }
        if let Some(mut old_vk) = prev_vk {
            zeroize_bytes(&mut old_vk);
        }
        Ok(())
    }

    pub fn lock_vault(&mut self) {
        if self.vault_locked || !self.is_pin_enabled() {
            return;
        }
        let _ = self.save();
        if let Some(vk) = &self.vault_key
            && let Ok(env) = self.build_envelope_with_key(vk)
        {
            self.data = scrubbed_shell_from_envelope(&env);
            self.locked_envelope = Some(env);
        }
        if let Some(mut vk) = self.vault_key.take() {
            zeroize_bytes(&mut vk);
        }
        self.vault_locked = true;
    }

    pub fn unlock_with_pin(&mut self, pin: &str, now: u64) -> Result<(), String> {
        if !self.vault_locked {
            return Ok(());
        }
        if self.data.pin_lockout_until > now {
            let rem = self.data.pin_lockout_until - now;
            return Err(format!("Terlalu banyak percobaan. Tunggu {rem} detik."));
        }
        if pin.trim().len() < 4 {
            return Err("Masukkan minimal 4 digit PIN.".to_owned());
        }

        if let Some(env) = self.locked_envelope.clone() {
            let salt =
                hex_decode(&env.salt_hex).ok_or_else(|| "Format salt brankas rusak.".to_owned())?;
            let nonce: [u8; 12] = hex_decode(&env.nonce_hex)
                .and_then(|v| v.try_into().ok())
                .ok_or_else(|| "Format nonce brankas rusak.".to_owned())?;
            let ct = hex_decode(&env.ciphertext_hex)
                .ok_or_else(|| "Format ciphertext brankas rusak.".to_owned())?;
            let tag: [u8; 16] = hex_decode(&env.tag_hex)
                .and_then(|v| v.try_into().ok())
                .ok_or_else(|| "Format tag integritas brankas rusak.".to_owned())?;

            let iters = env.kdf_iters.max(1);
            let (mut vk, verify_hash) = derive_vault_keys(pin, &salt, iters);
            let aad = vault_aad(&env.salt_hex, iters);

            let Ok(mut pt) = chacha20_poly1305_decrypt(&vk, &nonce, &aad, &ct, &tag) else {
                zeroize_bytes(&mut vk);
                self.data.pin_failed_attempts = self.data.pin_failed_attempts.saturating_add(1);
                let attempts = self.data.pin_failed_attempts;
                let lockout = lockout_duration_secs(attempts);
                let msg = if lockout > 0 {
                    self.data.pin_lockout_until = now.saturating_add(lockout);
                    format!("PIN salah ({attempts}x). Tunggu {lockout} detik.")
                } else {
                    format!("PIN salah (percobaan {attempts}/5).")
                };
                let _ = self.save();
                return Err(msg);
            };

            let parsed = serde_json::from_slice::<SavingsData>(&pt);
            zeroize_bytes(&mut pt);
            let mut decrypted = parsed.map_err(|_| {
                zeroize_bytes(&mut vk);
                "Isi brankas tidak dapat dibaca.".to_owned()
            })?;

            if !decrypted.pin_hash.is_empty()
                && let Some(expected_hash) = hex_decode(&decrypted.pin_hash)
                && !crate::security::ct_eq(&verify_hash, &expected_hash)
            {
                zeroize_bytes(&mut vk);
                return Err("Verifikasi kunci PIN gagal.".to_owned());
            }

            decrypted.pin_failed_attempts = 0;
            decrypted.pin_lockout_until = 0;
            decrypted.normalize_ids();
            self.data = decrypted;
            self.vault_key = Some(vk);
            self.vault_salt_hex = env.salt_hex;
            self.vault_kdf_iters = iters;
            self.vault_locked = false;
            self.locked_envelope = None;
            let _ = self.save();
            return Ok(());
        }

        if self.legacy_pin_locked
            && let Some(mut legacy) = self.legacy_data.clone()
        {
            let ok = verify_legacy_v3_pin(pin, &legacy.pin_salt, &legacy.pin_hash)
                || verify_pin_with_iterations(
                    pin,
                    &legacy.pin_salt,
                    &legacy.pin_hash,
                    PBKDF2_ITERATIONS,
                )
                .map(|mut vk| {
                    zeroize_bytes(&mut vk);
                    true
                })
                .unwrap_or(false);
            if !ok {
                self.data.pin_failed_attempts = self.data.pin_failed_attempts.saturating_add(1);
                let attempts = self.data.pin_failed_attempts;
                let lockout = lockout_duration_secs(attempts);
                let msg = if lockout > 0 {
                    self.data.pin_lockout_until = now.saturating_add(lockout);
                    format!("PIN salah ({attempts}x). Tunggu {lockout} detik.")
                } else {
                    format!("PIN salah (percobaan {attempts}/5).")
                };
                let _ = self.save();
                return Err(msg);
            }

            legacy.pin_failed_attempts = 0;
            legacy.pin_lockout_until = 0;
            legacy.normalize_ids();
            let salt = generate_salt();
            let salt_hex = hex_encode(&salt);
            let (vk, verify_hash) = derive_vault_keys(pin, &salt, PBKDF2_ITERATIONS);
            legacy.pin_salt = salt_hex.clone();
            legacy.pin_hash = hex_encode(&verify_hash);

            self.data = legacy;
            self.vault_key = Some(vk);
            self.vault_salt_hex = salt_hex;
            self.vault_kdf_iters = PBKDF2_ITERATIONS;
            self.vault_locked = false;
            self.legacy_pin_locked = false;
            self.legacy_data = None;
            let _ = self.save();
            return Ok(());
        }

        Err("Status brankas tidak valid.".to_owned())
    }

    pub fn export_backup(&self, export_dir: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
        fs::create_dir_all(export_dir)?;
        set_owner_only_permissions(export_dir, true);
        let now = Local::now();
        let filename = format!(
            "saku-backup-{:04}{:02}{:02}-{:02}{:02}{:02}.json",
            now.year(),
            now.month(),
            now.day(),
            now.hour(),
            now.minute(),
            now.second()
        );
        let target = export_dir.join(filename);
        let mut bytes = self.serialize_for_storage()?;
        write_secure_file(&target, &bytes)?;
        zeroize_bytes(&mut bytes);
        Ok(target)
    }

    pub fn list_backups(export_dir: &Path) -> Vec<BackupFileInfo> {
        let Ok(entries) = fs::read_dir(export_dir) else {
            return Vec::new();
        };
        let mut items = Vec::new();
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() || meta.len() > MAX_BACKUP_BYTES {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if !is_safe_backup_filename(&name) {
                continue;
            }
            let modified_secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            items.push(BackupFileInfo {
                filename: name,
                modified_secs,
                size_bytes: meta.len(),
            });
        }
        items.sort_by(|a, b| b.modified_secs.cmp(&a.modified_secs));
        items.truncate(10);
        items
    }

    pub fn export_payload_string(&self) -> Result<String, String> {
        if self.vault_locked {
            return Err("Brankas sedang terkunci. Buka PIN terlebih dahulu.".to_owned());
        }
        let mut bytes = self
            .serialize_for_storage()
            .map_err(|_| "Gagal menyiapkan data ekspor.".to_owned())?;
        let text = String::from_utf8(bytes.clone())
            .map_err(|_| "Gagal mengonversi data ekspor ke UTF-8.".to_owned());
        zeroize_bytes(&mut bytes);
        text
    }

    pub fn import_payload_str(
        &mut self,
        export_dir: &Path,
        raw_input: &str,
        backup_pin: Option<&str>,
    ) -> Result<ImportOutcome, String> {
        if self.vault_locked {
            return Err("Buka brankas dengan PIN terlebih dahulu.".to_owned());
        }
        let mut trimmed = raw_input.trim();
        if let Some(stripped) = trimmed.strip_prefix("```json") {
            trimmed = stripped.trim();
            if let Some(end_stripped) = trimmed.strip_suffix("```") {
                trimmed = end_stripped.trim();
            }
        } else if let Some(stripped) = trimmed.strip_prefix("```") {
            trimmed = stripped.trim();
            if let Some(end_stripped) = trimmed.strip_suffix("```") {
                trimmed = end_stripped.trim();
            }
        }

        if trimmed.is_empty() {
            return Err("Data JSON backup masih kosong.".to_owned());
        }
        if trimmed.len() > MAX_BACKUP_BYTES as usize {
            return Err("Ukuran data backup terlalu besar (maks. 5 MB).".to_owned());
        }

        let parsed = if let Ok(env) = serde_json::from_str::<VaultEnvelope>(trimmed)
            && env.saku_vault_version == 1
            && env.cipher == "chacha20-poly1305"
        {
            ParsedDiskFile::Vault(env)
        } else {
            serde_json::from_str::<SavingsData>(trimmed)
                .map(ParsedDiskFile::Plain)
                .map_err(|_| "Format JSON backup tidak valid atau rusak.".to_owned())?
        };

        let mut restored = match parsed {
            ParsedDiskFile::Plain(data) => data,
            ParsedDiskFile::Vault(env) => {
                let iters = env.kdf_iters;
                if !(1_000..=300_000).contains(&iters) {
                    return Err("Parameter keamanan file backup tidak valid.".to_owned());
                }
                let salt = hex_decode(&env.salt_hex)
                    .ok_or_else(|| "Format salt backup terenkripsi rusak.".to_owned())?;
                let nonce: [u8; 12] = hex_decode(&env.nonce_hex)
                    .and_then(|v| v.try_into().ok())
                    .ok_or_else(|| "Nonce backup terenkripsi rusak.".to_owned())?;
                let ct = hex_decode(&env.ciphertext_hex)
                    .ok_or_else(|| "Ciphertext backup terenkripsi rusak.".to_owned())?;
                let tag: [u8; 16] = hex_decode(&env.tag_hex)
                    .and_then(|v| v.try_into().ok())
                    .ok_or_else(|| "Tag integritas backup terenkripsi rusak.".to_owned())?;
                let aad = vault_aad(&env.salt_hex, iters);

                let pin_clean = backup_pin.map(str::trim).filter(|s| !s.is_empty());
                if let Some(pin) = pin_clean {
                    let (mut vk, verify_hash) = derive_vault_keys(pin, &salt, iters);
                    let pt_res = chacha20_poly1305_decrypt(&vk, &nonce, &aad, &ct, &tag);
                    zeroize_bytes(&mut vk);
                    let mut pt = pt_res
                        .map_err(|_| "PIN backup salah atau data terenkripsi rusak.".to_owned())?;
                    let parsed_data = serde_json::from_slice::<SavingsData>(&pt)
                        .map_err(|_| "Isi backup terenkripsi tidak valid.".to_owned());
                    zeroize_bytes(&mut pt);
                    let decrypted = parsed_data?;
                    if !decrypted.pin_hash.is_empty()
                        && let Some(expected_hash) = hex_decode(&decrypted.pin_hash)
                        && !crate::security::ct_eq(&verify_hash, &expected_hash)
                    {
                        return Err("Verifikasi PIN backup gagal.".to_owned());
                    }
                    decrypted
                } else if let Some(vk) = &self.vault_key
                    && env.salt_hex == self.vault_salt_hex
                    && iters == self.vault_kdf_iters
                {
                    let mut pt = chacha20_poly1305_decrypt(vk, &nonce, &aad, &ct, &tag)
                        .map_err(|e| e.to_owned())?;
                    let res = serde_json::from_slice::<SavingsData>(&pt)
                        .map_err(|_| "Isi backup terenkripsi tidak valid.".to_owned());
                    zeroize_bytes(&mut pt);
                    res?
                } else {
                    return Ok(ImportOutcome::NeedsBackupPin);
                }
            }
        };

        // Snapshot current data before overwriting (encrypted if PIN is enabled).
        if !self.data.goals.is_empty() || !self.data.entries.is_empty() {
            let now = Local::now();
            let snap_name = format!(
                "pre-restore-{:04}{:02}{:02}-{:02}{:02}{:02}.json",
                now.year(),
                now.month(),
                now.day(),
                now.hour(),
                now.minute(),
                now.second()
            );
            let snap_path = export_dir.join(snap_name);
            if let Ok(mut snap_bytes) = self.serialize_for_storage() {
                let _ = fs::create_dir_all(export_dir);
                let _ = write_secure_file(&snap_path, &snap_bytes);
                zeroize_bytes(&mut snap_bytes);
            }
        }

        // Preserve this device's active PIN credentials (or clear old vault PIN if current device has no PIN).
        if self.is_pin_enabled() {
            restored.pin_salt = self.data.pin_salt.clone();
            restored.pin_hash = self.data.pin_hash.clone();
            restored.pin_failed_attempts = 0;
            restored.pin_lockout_until = 0;
        } else {
            restored.pin_salt.clear();
            restored.pin_hash.clear();
            restored.pin_failed_attempts = 0;
            restored.pin_lockout_until = 0;
        }
        restored.normalize_ids();

        let prev = self.data.clone();
        self.data = restored;
        if self.save().is_err() {
            self.data = prev;
            return Err("Gagal menyimpan data hasil impor.".to_owned());
        }
        Ok(ImportOutcome::Imported {
            goals: self.data.goals.len(),
            entries: self.data.entries.len(),
        })
    }

    pub fn restore_backup(&mut self, export_dir: &Path, filename: &str) -> Result<usize, String> {
        if self.vault_locked {
            return Err("Buka brankas dengan PIN terlebih dahulu.".to_owned());
        }
        if !is_safe_backup_filename(filename) {
            return Err("Nama file backup tidak valid.".to_owned());
        }
        let target = export_dir.join(filename);
        let meta = fs::metadata(&target).map_err(|_| "File backup tidak ditemukan.".to_owned())?;
        if !meta.is_file() || meta.len() > MAX_BACKUP_BYTES {
            return Err("Ukuran atau jenis file backup tidak valid.".to_owned());
        }
        let raw = fs::read_to_string(&target)
            .map_err(|_| "Format JSON backup rusak atau tidak dapat dibaca.".to_owned())?;
        match self.import_payload_str(export_dir, &raw, None)? {
            ImportOutcome::Imported { goals, .. } => Ok(goals),
            ImportOutcome::NeedsBackupPin => Err(
                "File backup ini terenkripsi PIN berbeda. Gunakan menu Impor & Ekspor dan masukkan PIN backup."
                    .to_owned(),
            ),
        }
    }

    pub fn export_csv_string(&self) -> Result<String, String> {
        if self.vault_locked {
            return Err("Brankas sedang terkunci.".to_owned());
        }
        let mut csv = String::from(
            "\u{FEFF}Tanggal,Waktu,Jenis,Target,Tujuan Transfer,Sumber Dana,Nominal (Rp),Catatan\n",
        );
        for entry in &self.data.entries {
            let (date_str, time_str) = DateTime::<Utc>::from_timestamp(entry.created_at as i64, 0)
                .map(|d| d.with_timezone(&Local))
                .map(|d| {
                    (
                        format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day()),
                        format!("{:02}:{:02}", d.hour(), d.minute()),
                    )
                })
                .unwrap_or_else(|| ("-".into(), "-".into()));
            let kind_str = match entry.kind {
                EntryKind::Deposit => "Setor",
                EntryKind::Expense => "Pakai",
                EntryKind::Transfer => "Pindah Saldo",
            };
            csv.push_str(&format!(
                "{},{},{},{},{},{},{},{}\n",
                escape_csv_cell(&date_str),
                escape_csv_cell(&time_str),
                escape_csv_cell(kind_str),
                escape_csv_cell(&entry.goal_name),
                escape_csv_cell(&entry.target_goal_name),
                escape_csv_cell(entry.wallet.label()),
                entry.amount,
                escape_csv_cell(&entry.note),
            ));
        }
        Ok(csv)
    }

    pub fn export_csv(&self, export_dir: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let csv = self.export_csv_string().map_err(std::io::Error::other)?;
        fs::create_dir_all(export_dir)?;
        set_owner_only_permissions(export_dir, true);
        let now = Local::now();
        let filename = format!(
            "saku-laporan-{:04}{:02}{:02}-{:02}{:02}{:02}.csv",
            now.year(),
            now.month(),
            now.day(),
            now.hour(),
            now.minute(),
            now.second()
        );
        let target = export_dir.join(filename);
        write_secure_file(&target, csv.as_bytes())?;
        Ok(target)
    }
}

pub fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

pub fn icon_to_index(icon: &str) -> i32 {
    CATEGORY_ICONS
        .iter()
        .position(|&candidate| candidate == icon)
        .unwrap_or(0) as i32
}

pub fn index_to_icon(index: i32) -> &'static str {
    CATEGORY_ICONS
        .get(index.max(0) as usize)
        .copied()
        .unwrap_or("🌻")
}

pub fn parse_rupiah_input(raw: &str) -> Option<u64> {
    let cleaned = raw
        .trim()
        .replace("Rp", "")
        .replace("rp", "")
        .replace(['.', ',', ' ', '_'], "");
    if cleaned.is_empty() {
        return None;
    }
    let parsed = cleaned.parse::<u64>().ok()?;
    if parsed > MAX_RUPIAH {
        return None;
    }
    Some(parsed)
}

pub fn format_rupiah(value: u64) -> String {
    let digits = value.to_string();
    let mut formatted = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, character) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            formatted.push('.');
        }
        formatted.push(character);
    }
    format!("Rp {formatted}")
}

pub fn format_compact_rupiah(value: u64) -> String {
    if value >= 1_000_000_000 {
        let whole = value / 1_000_000_000;
        let tenth = (value % 1_000_000_000) / 100_000_000;
        if tenth == 0 {
            format!("Rp {whole}M")
        } else {
            format!("Rp {whole},{tenth}M")
        }
    } else if value >= 1_000_000 {
        let whole = value / 1_000_000;
        let tenth = (value % 1_000_000) / 100_000;
        if tenth == 0 {
            format!("Rp {whole}jt")
        } else {
            format!("Rp {whole},{tenth}jt")
        }
    } else if value >= 1_000 {
        format!("Rp {}rb", value / 1_000)
    } else {
        format!("Rp {value}")
    }
}

pub fn format_signed_rupiah(value: i128) -> String {
    if value < 0 {
        format!(
            "−{}",
            format_rupiah(value.unsigned_abs().min(u64::MAX as u128) as u64)
        )
    } else if value > 0 {
        format!("+{}", format_rupiah(value.min(u64::MAX as i128) as u64))
    } else {
        format_rupiah(0)
    }
}

pub fn format_masked(text: String, hide_balances: bool) -> String {
    if hide_balances {
        "Rp ••••••".to_owned()
    } else {
        text
    }
}

fn indonesian_month(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "Mei",
        6 => "Jun",
        7 => "Jul",
        8 => "Agu",
        9 => "Sep",
        10 => "Okt",
        11 => "Nov",
        _ => "Des",
    }
}

pub fn date_time_label(timestamp: u64, today: DateTime<Local>) -> String {
    let Some(date) =
        DateTime::<Utc>::from_timestamp(timestamp as i64, 0).map(|date| date.with_timezone(&Local))
    else {
        return "Catatan".into();
    };
    let time_part = format!("{:02}:{:02}", date.hour(), date.minute());
    let today_naive = today.date_naive();
    let date_naive = date.date_naive();
    if date_naive == today_naive {
        return format!("Hari ini · {time_part}");
    }
    if today_naive.pred_opt() == Some(date_naive) {
        return format!("Kemarin · {time_part}");
    }
    format!(
        "{} {} {}",
        date.day(),
        indonesian_month(date.month()),
        date.year()
    )
}

pub fn time_of_day_greeting(hour: u32) -> &'static str {
    match hour {
        4..=10 => "Selamat pagi",
        11..=14 => "Selamat siang",
        15..=17 => "Selamat sore",
        _ => "Selamat malam",
    }
}

pub fn savings_level(total: u64) -> u32 {
    match total {
        0..=49_999 => 1,
        50_000..=199_999 => 2,
        200_000..=499_999 => 3,
        500_000..=1_499_999 => 4,
        1_500_000..=4_999_999 => 5,
        _ => 6,
    }
}

pub fn mascot_stage_name(level: u32) -> &'static str {
    match level {
        1 => "Tunas Kecil",
        2 => "Kuncup Ceria",
        3 => "Mekar Matahari",
        4 => "Bintang Saku",
        5 => "Penjaga Impian",
        _ => "Sultan Matahari",
    }
}

pub fn level_bounds(level: u32) -> (u64, Option<(u64, &'static str)>) {
    match level {
        1 => (0, Some((50_000, "Kuncup Ceria"))),
        2 => (50_000, Some((200_000, "Mekar Matahari"))),
        3 => (200_000, Some((500_000, "Bintang Saku"))),
        4 => (500_000, Some((1_500_000, "Penjaga Impian"))),
        5 => (1_500_000, Some((5_000_000, "Sultan Matahari"))),
        _ => (5_000_000, None),
    }
}

pub fn level_progress_percent(total: u64) -> i32 {
    let level = savings_level(total);
    let (start, next) = level_bounds(level);
    let Some((end, _)) = next else {
        return 100;
    };
    let span = end.saturating_sub(start).max(1);
    let earned = total.saturating_sub(start).min(span);
    ((earned as f64 / span as f64) * 100.0).round() as i32
}

pub fn mascot_next_text(level: u32, total: u64, hide_balances: bool) -> String {
    let (_, next) = level_bounds(level);
    let Some((next_total, next_stage)) = next else {
        return "Saku sudah mekar maksimal! ☀️".to_owned();
    };
    let diff = next_total.saturating_sub(total);
    let amount_str = format_masked(format_compact_rupiah(diff), hide_balances);
    format!("{amount_str} lagi ke {next_stage} 🌱")
}

pub fn saving_streak(entries: &[Entry], today: DateTime<Local>) -> u32 {
    let saved_days = entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::Deposit)
        .filter_map(|entry| DateTime::<Utc>::from_timestamp(entry.created_at as i64, 0))
        .map(|date| date.with_timezone(&Local).date_naive())
        .collect::<HashSet<_>>();

    let mut day = today.date_naive();
    if !saved_days.contains(&day) {
        let Some(yesterday) = day.pred_opt() else {
            return 0;
        };
        day = yesterday;
    }

    let mut streak = 0;
    while saved_days.contains(&day) {
        streak += 1;
        let Some(previous_day) = day.pred_opt() else {
            break;
        };
        day = previous_day;
    }
    streak
}

pub fn best_saving_streak(entries: &[Entry]) -> u32 {
    let mut days = entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::Deposit)
        .filter_map(|entry| DateTime::<Utc>::from_timestamp(entry.created_at as i64, 0))
        .map(|date| date.with_timezone(&Local).date_naive())
        .collect::<Vec<_>>();
    if days.is_empty() {
        return 0;
    }
    days.sort();
    days.dedup();

    let mut best = 1_u32;
    let mut current = 1_u32;
    for pair in days.windows(2) {
        if pair[0].succ_opt() == Some(pair[1]) {
            current += 1;
            best = best.max(current);
        } else {
            current = 1;
        }
    }
    best
}

pub fn today_deposited(entries: &[Entry], today: DateTime<Local>) -> u64 {
    let today_naive = today.date_naive();
    entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::Deposit)
        .filter(|entry| {
            DateTime::<Utc>::from_timestamp(entry.created_at as i64, 0)
                .map(|date| date.with_timezone(&Local).date_naive())
                == Some(today_naive)
        })
        .fold(0_u64, |acc, entry| acc.saturating_add(entry.amount))
}

pub fn daily_mission_progress(today_saved: u64, target: u64) -> i32 {
    if target == 0 {
        return 100;
    }
    ((today_saved.min(target) as f64 / target as f64) * 100.0).round() as i32
}

#[derive(Debug, Clone)]
pub struct DayStat {
    pub label: &'static str,
    pub saved_amount: u64,
    pub has_saved: bool,
    pub is_today: bool,
    pub is_future: bool,
    pub bar_percent: i32,
}

pub fn weekly_breakdown(entries: &[Entry], today: DateTime<Local>) -> Vec<DayStat> {
    let week_start =
        today.date_naive() - Duration::days(today.weekday().num_days_from_monday() as i64);
    let week_labels = ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"];

    let mut per_day = [0_u64; 7];
    for entry in entries.iter().filter(|e| e.kind == EntryKind::Deposit) {
        if let Some(date) = DateTime::<Utc>::from_timestamp(entry.created_at as i64, 0) {
            let naive = date.with_timezone(&Local).date_naive();
            let offset = (naive - week_start).num_days();
            if (0..7).contains(&offset) {
                per_day[offset as usize] = per_day[offset as usize].saturating_add(entry.amount);
            }
        }
    }

    let max_day = per_day.iter().copied().max().unwrap_or(0);
    let today_naive = today.date_naive();

    (0..7)
        .map(|index| {
            let date = week_start + Duration::days(index as i64);
            let amount = per_day[index];
            let bar_percent = if amount == 0 || max_day == 0 {
                0
            } else {
                (((amount as f64 / max_day as f64) * 100.0).round() as i32).max(14)
            };
            DayStat {
                label: week_labels[index],
                saved_amount: amount,
                has_saved: amount > 0,
                is_today: date == today_naive,
                is_future: date > today_naive,
                bar_percent,
            }
        })
        .collect()
}

pub fn deadline_from_choice(choice: i32, now: u64) -> Option<u64> {
    match choice {
        1 => Some(now.saturating_add(30 * 86_400)),
        2 => Some(now.saturating_add(90 * 86_400)),
        3 => Some(now.saturating_add(180 * 86_400)),
        4 => Some(now.saturating_add(365 * 86_400)),
        _ => None,
    }
}

pub fn choice_from_deadline(deadline: Option<u64>, now: u64) -> i32 {
    let Some(dl) = deadline else {
        return 0;
    };
    if dl <= now {
        return 1;
    }
    let days = (dl - now) / 86_400;
    if days <= 45 {
        1
    } else if days <= 120 {
        2
    } else if days <= 240 {
        3
    } else {
        4
    }
}

pub fn goal_pace_text(goal: &Goal, entries: &[Entry], now: u64, hide_balances: bool) -> String {
    if goal.archived {
        return "Diarsipkan · Impian selesai 🏆".to_owned();
    }
    if goal.saved >= goal.target {
        return "Impian tercapai! ✨".to_owned();
    }
    let remaining = goal.target.saturating_sub(goal.saved);
    if let Some(deadline) = goal.deadline_at {
        if deadline <= now {
            return format!(
                "Lewat tenggat · sisa {}",
                format_masked(format_compact_rupiah(remaining), hide_balances)
            );
        }
        let days_left = ((deadline - now) + 86_399) / 86_400;
        let days_left = days_left.max(1);
        let daily = remaining.div_ceil(days_left);
        return format!(
            "Saran {}/hari · {} hari lagi",
            format_masked(format_compact_rupiah(daily), hide_balances),
            days_left
        );
    }

    // Smart completion projection based on 30-day deposit pace for this goal.
    let window_start = now.saturating_sub(30 * 86_400);
    let recent_sum: u64 = entries
        .iter()
        .filter(|e| {
            e.kind == EntryKind::Deposit
                && (e.goal_id == goal.id || e.goal_name == goal.name)
                && e.created_at >= window_start
                && e.created_at <= now
        })
        .fold(0_u64, |acc, e| acc.saturating_add(e.amount));

    let base_text = format!(
        "Sisa {}",
        format_masked(format_rupiah(remaining), hide_balances)
    );
    if recent_sum > 0 && !hide_balances {
        let daily_rate = (recent_sum as f64) / 30.0;
        let est_days = ((remaining as f64) / daily_rate).ceil() as u64;
        if est_days <= 3650 {
            if est_days >= 60 {
                let est_months = est_days.div_ceil(30);
                return format!("{base_text} · Est. ~{est_months} bln lagi");
            }
            return format!("{base_text} · Est. ~{est_days} hr lagi");
        }
    }
    base_text
}

#[derive(Debug, Clone)]
pub struct AnalyticsSummary {
    pub monthly_inflow: u64,
    pub monthly_outflow: u64,
    pub monthly_net: i128,
    pub average_deposit: u64,
    pub largest_deposit: u64,
    pub retention_percent: i32,
    pub total_saved: u64,
    pub lifetime_saved: u64,
    pub total_target: u64,
    pub overall_progress: i32,
    pub completed_goals: usize,
    pub active_goals: usize,
    pub archived_goals: usize,
}

pub fn compute_analytics(data: &SavingsData, now: DateTime<Local>) -> AnalyticsSummary {
    let current_year = now.year();
    let current_month = now.month();

    let mut monthly_inflow = 0_u64;
    let mut monthly_outflow = 0_u64;
    let mut deposit_sum = 0_u64;
    let mut deposit_count = 0_u64;
    let mut largest_deposit = 0_u64;
    let mut total_inflow = 0_u64;
    let mut total_outflow = 0_u64;

    for entry in &data.entries {
        let is_this_month = DateTime::<Utc>::from_timestamp(entry.created_at as i64, 0)
            .map(|d| d.with_timezone(&Local))
            .is_some_and(|d| d.year() == current_year && d.month() == current_month);

        match entry.kind {
            EntryKind::Deposit => {
                total_inflow = total_inflow.saturating_add(entry.amount);
                deposit_sum = deposit_sum.saturating_add(entry.amount);
                deposit_count += 1;
                largest_deposit = largest_deposit.max(entry.amount);
                if is_this_month {
                    monthly_inflow = monthly_inflow.saturating_add(entry.amount);
                }
            }
            EntryKind::Expense => {
                total_outflow = total_outflow.saturating_add(entry.amount);
                if is_this_month {
                    monthly_outflow = monthly_outflow.saturating_add(entry.amount);
                }
            }
            EntryKind::Transfer => {}
        }
    }

    let monthly_net = (monthly_inflow as i128).saturating_sub(monthly_outflow as i128);
    let average_deposit = if deposit_count == 0 {
        0
    } else {
        deposit_sum / deposit_count
    };
    let retention_percent = if total_inflow == 0 || total_outflow >= total_inflow {
        0
    } else {
        (((total_inflow - total_outflow) as f64 / total_inflow as f64) * 100.0).round() as i32
    };

    let active_list: Vec<&Goal> = data.goals.iter().filter(|g| !g.archived).collect();
    let total_saved: u64 = active_list
        .iter()
        .fold(0_u64, |acc, g| acc.saturating_add(g.saved));
    let archived_saved: u64 = data
        .goals
        .iter()
        .filter(|g| g.archived)
        .fold(0_u64, |acc, g| acc.saturating_add(g.saved));
    let lifetime_saved = total_saved.saturating_add(archived_saved);
    let total_target: u64 = active_list
        .iter()
        .fold(0_u64, |acc, g| acc.saturating_add(g.target));
    let overall_progress = if total_target == 0 {
        0
    } else {
        ((total_saved.min(total_target) as f64 / total_target as f64) * 100.0).round() as i32
    };
    let completed_goals = active_list.iter().filter(|g| g.saved >= g.target).count();
    let active_goals = active_list.len().saturating_sub(completed_goals);
    let archived_goals = data.goals.iter().filter(|g| g.archived).count();

    AnalyticsSummary {
        monthly_inflow,
        monthly_outflow,
        monthly_net,
        average_deposit,
        largest_deposit,
        retention_percent,
        total_saved,
        lifetime_saved,
        total_target,
        overall_progress,
        completed_goals,
        active_goals,
        archived_goals,
    }
}

#[derive(Debug, Clone)]
pub struct WalletStat {
    pub wallet: WalletKind,
    pub net_amount: u64,
    pub percent: i32,
}

pub fn wallet_breakdown(data: &SavingsData) -> Vec<WalletStat> {
    let mut totals = [0_i128; 4];
    for entry in &data.entries {
        let idx = entry.wallet.to_index() as usize;
        match entry.kind {
            EntryKind::Deposit => totals[idx] = totals[idx].saturating_add(entry.amount as i128),
            EntryKind::Expense => totals[idx] = totals[idx].saturating_sub(entry.amount as i128),
            EntryKind::Transfer => {}
        }
    }
    let positive: [u64; 4] = [
        totals[0].max(0) as u64,
        totals[1].max(0) as u64,
        totals[2].max(0) as u64,
        totals[3].max(0) as u64,
    ];
    let grand: u64 = positive.iter().copied().sum();

    [
        WalletKind::Cash,
        WalletKind::Bank,
        WalletKind::EWallet,
        WalletKind::Investment,
    ]
    .into_iter()
    .enumerate()
    .map(|(i, wallet)| {
        let net_amount = positive[i];
        let percent = if grand == 0 {
            0
        } else {
            ((net_amount as f64 / grand as f64) * 100.0).round() as i32
        };
        WalletStat {
            wallet,
            net_amount,
            percent,
        }
    })
    .collect()
}

pub fn wallet_account_balance(data: &SavingsData, wallet_id: u64) -> i128 {
    let Some(wallet) = data
        .wallet_accounts
        .iter()
        .find(|wallet| wallet.id == wallet_id)
    else {
        return 0;
    };
    if wallet.role == WalletRole::Savings {
        return data.goals.iter().fold(0_i128, |total, goal| {
            total.saturating_add(goal.saved as i128)
        });
    }

    data.wallet_entries
        .iter()
        .filter(|entry| entry.wallet_id == wallet_id)
        .fold(0_i128, |balance, entry| {
            if entry.is_income {
                balance.saturating_add(entry.amount as i128)
            } else {
                balance.saturating_sub(entry.amount as i128)
            }
        })
}

pub fn add_wallet_account(data: &mut SavingsData, name: &str) -> Result<u64, String> {
    if data.wallet_accounts.len() >= MAX_APP_WALLETS {
        return Err("Untuk sekarang maksimal 3 dompet dulu ya.".to_owned());
    }
    let clean_name = sanitize_text(name, 24);
    if clean_name.is_empty() {
        return Err("Nama dompet belum diisi.".to_owned());
    }
    if data
        .wallet_accounts
        .iter()
        .any(|wallet| wallet.name.eq_ignore_ascii_case(&clean_name))
    {
        return Err("Nama dompet itu sudah dipakai.".to_owned());
    }

    let id = data.alloc_id();
    data.wallet_accounts.push(WalletAccount {
        id,
        name: clean_name,
        role: WalletRole::General,
        card_template: 2,
        card_image_path: String::new(),
    });
    Ok(id)
}

pub fn record_wallet_entry(
    data: &mut SavingsData,
    wallet_id: u64,
    amount: u64,
    is_income: bool,
    note: &str,
    category: &str,
    now: u64,
) -> Result<(), String> {
    if amount == 0 || amount > MAX_RUPIAH {
        return Err("Nominalnya perlu antara Rp 1 hingga Rp 1.000T.".to_owned());
    }
    if !data
        .wallet_accounts
        .iter()
        .any(|wallet| wallet.id == wallet_id && wallet.role == WalletRole::General)
    {
        return Err("Pilih dompet biasa yang masih aktif.".to_owned());
    }

    let id = data.alloc_id();
    data.wallet_entries.push(WalletLedgerEntry {
        id,
        wallet_id,
        amount,
        is_income,
        note: sanitize_text(note, 80),
        category: sanitize_wallet_category(category),
        created_at: now,
    });
    Ok(())
}

#[derive(Debug, Clone)]
pub struct BadgeCalc {
    pub title: &'static str,
    pub desc: &'static str,
    pub progress_text: String,
    pub unlocked: bool,
    pub icon_kind: i32,
    pub progress: i32,
}

pub fn compute_badges(data: &SavingsData, now: DateTime<Local>) -> Vec<BadgeCalc> {
    let lifetime_saved: u64 = data
        .goals
        .iter()
        .fold(0_u64, |acc, g| acc.saturating_add(g.saved));
    let deposit_count = data
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::Deposit)
        .count() as u64;
    let best_streak =
        best_saving_streak(&data.entries).max(saving_streak(&data.entries, now)) as u64;
    let goal_count = data.goals.len() as u64;
    let completed_count = data.goals.iter().filter(|g| g.saved >= g.target).count() as u64;

    let pct = |cur: u64, req: u64| -> i32 {
        if req == 0 {
            100
        } else {
            ((cur.min(req) as f64 / req as f64) * 100.0).round() as i32
        }
    };

    vec![
        BadgeCalc {
            title: "Langkah Pertama",
            desc: "Catat setoran tabungan pertamamu",
            progress_text: if deposit_count >= 1 {
                "Terbuka!".into()
            } else {
                "0 / 1 setoran".into()
            },
            unlocked: deposit_count >= 1,
            icon_kind: 0,
            progress: pct(deposit_count, 1),
        },
        BadgeCalc {
            title: "Pemimpi Hebat",
            desc: "Buat minimal 3 target impian",
            progress_text: format!("{}/3 target", goal_count.min(3)),
            unlocked: goal_count >= 3,
            icon_kind: 1,
            progress: pct(goal_count, 3),
        },
        BadgeCalc {
            title: "Rajin 3 Hari",
            desc: "Menabung 3 hari beruntun",
            progress_text: format!("{}/3 hari", best_streak.min(3)),
            unlocked: best_streak >= 3,
            icon_kind: 2,
            progress: pct(best_streak, 3),
        },
        BadgeCalc {
            title: "Konsisten 7 Hari",
            desc: "Jaga streak menabung seminggu penuh",
            progress_text: format!("{}/7 hari", best_streak.min(7)),
            unlocked: best_streak >= 7,
            icon_kind: 2,
            progress: pct(best_streak, 7),
        },
        BadgeCalc {
            title: "Tabungan 100K",
            desc: "Kumpulkan total tabungan Rp 100.000",
            progress_text: format!("{}%", pct(lifetime_saved, 100_000)),
            unlocked: lifetime_saved >= 100_000,
            icon_kind: 3,
            progress: pct(lifetime_saved, 100_000),
        },
        BadgeCalc {
            title: "Klub Sejuta",
            desc: "Capai total tabungan Rp 1.000.000",
            progress_text: format!("{}%", pct(lifetime_saved, 1_000_000)),
            unlocked: lifetime_saved >= 1_000_000,
            icon_kind: 3,
            progress: pct(lifetime_saved, 1_000_000),
        },
        BadgeCalc {
            title: "Mimpi Jadi Nyata",
            desc: "Selesaikan minimal 1 target hingga 100%",
            progress_text: if completed_count >= 1 {
                format!("{completed_count} tercapai!")
            } else {
                "0 / 1 target".into()
            },
            unlocked: completed_count >= 1,
            icon_kind: 3,
            progress: pct(completed_count, 1),
        },
        BadgeCalc {
            title: "Penabung Tangguh",
            desc: "Lakukan 10 kali setoran tabungan",
            progress_text: format!("{}/10 setoran", deposit_count.min(10)),
            unlocked: deposit_count >= 10,
            icon_kind: 0,
            progress: pct(deposit_count, 10),
        },
    ]
}

pub fn mascot_speech_quote(data: &SavingsData, now: DateTime<Local>, poke_count: u32) -> String {
    let today_saved = today_deposited(&data.entries, now);
    let streak = saving_streak(&data.entries, now);
    if poke_count > 0 {
        let quotes = [
            "Hihi geli tau dielus terus~ 🌻",
            "Semangat nabung hari ini ya!",
            "Koin kecilmu hari ini bikin aku tumbuh!",
            "Pelan-pelan aja, yang penting konsisten ✨",
            "Aku bangga sama kamu hari ini! 💛",
            "Yeay! Makasih udah mampir menyapa aku!",
            "Satu langkah kecil lagi menuju impianmu 🌱",
            "Hehe, aku joget dulu buat semangatin kamu! 🎶",
        ];
        return quotes[(poke_count as usize) % quotes.len()].to_owned();
    }
    if data.goals.iter().all(|g| g.archived) {
        return "Yuk buat target impian pertamamu!".to_owned();
    }
    if !due_recurring_plans(data, now_seconds()).is_empty() {
        return "Ada jadwal nabung rutin hari ini nih 📅".to_owned();
    }
    if today_saved >= data.daily_mission_target && data.daily_mission_target > 0 {
        return "Misi hari ini tuntas! Keren banget! ✨".to_owned();
    }
    if streak >= 3 {
        return format!("Streak {streak} hari! Pertahankan terus ya 🔥");
    }
    if today_saved > 0 {
        return "Bagus! Sedikit lagi misi hari ini tuntas 🌱".to_owned();
    }
    "Tap aku atau sisihkan Rp5.000 hari ini ya!".to_owned()
}

pub fn add_goal(
    data: &mut SavingsData,
    name: &str,
    target: u64,
    icon: &str,
    accent_index: u8,
    deadline_choice: i32,
    now: u64,
) -> Result<u64, &'static str> {
    let clean_name = sanitize_text(name, 36);
    if clean_name.is_empty() {
        return Err("Nama impian perlu diisi dulu ya.");
    }
    if target == 0 || target > MAX_RUPIAH {
        return Err("Nominal target tidak valid.");
    }
    let id = data.alloc_id();
    let clean_icon = if icon.trim().is_empty() {
        "🌻".to_owned()
    } else {
        icon.trim().to_owned()
    };
    data.goals.push(Goal {
        id,
        name: clean_name,
        icon: clean_icon,
        target,
        saved: 0,
        accent_index: accent_index % 6,
        pinned: false,
        locked: false,
        archived: false,
        created_at: now,
        deadline_at: deadline_from_choice(deadline_choice, now),
    });
    Ok(id)
}

pub fn update_goal(
    data: &mut SavingsData,
    goal_id: u64,
    name: &str,
    target: u64,
    icon: &str,
    accent_index: u8,
    deadline_choice: i32,
    deadline_modified: bool,
    now: u64,
) -> Result<(), &'static str> {
    let clean_name = sanitize_text(name, 36);
    if clean_name.is_empty() {
        return Err("Nama impian tidak boleh kosong.");
    }
    if target == 0 || target > MAX_RUPIAH {
        return Err("Nominal target tidak valid.");
    }
    let Some(goal) = data.goals.iter_mut().find(|g| g.id == goal_id) else {
        return Err("Target tidak ditemukan.");
    };
    let clean_icon = if icon.trim().is_empty() {
        goal.icon.clone()
    } else {
        icon.trim().to_owned()
    };
    goal.name = clean_name.clone();
    goal.target = target;
    goal.icon = clean_icon.clone();
    goal.accent_index = accent_index % 6;

    if deadline_modified {
        goal.deadline_at = deadline_from_choice(deadline_choice, now);
    }

    for entry in &mut data.entries {
        if entry.goal_id == goal_id {
            entry.goal_name = clean_name.clone();
            if entry.kind == EntryKind::Deposit {
                entry.icon = clean_icon.clone();
            }
        }
        if entry.target_goal_id == Some(goal_id) {
            entry.target_goal_name = clean_name.clone();
        }
    }
    Ok(())
}

pub fn delete_goal(data: &mut SavingsData, goal_id: u64) -> Result<String, &'static str> {
    let Some(pos) = data.goals.iter().position(|g| g.id == goal_id) else {
        return Err("Target tidak ditemukan.");
    };
    let removed = data.goals.remove(pos);
    data.recurring_plans.retain(|p| p.goal_id != goal_id);
    Ok(removed.name)
}

pub fn toggle_pin_goal(data: &mut SavingsData, goal_id: u64) -> Option<bool> {
    let goal = data.goals.iter_mut().find(|g| g.id == goal_id)?;
    goal.pinned = !goal.pinned;
    Some(goal.pinned)
}

pub fn toggle_lock_goal(data: &mut SavingsData, goal_id: u64) -> Option<bool> {
    let goal = data.goals.iter_mut().find(|g| g.id == goal_id)?;
    goal.locked = !goal.locked;
    Some(goal.locked)
}

pub fn toggle_archive_goal(data: &mut SavingsData, goal_id: u64) -> Option<bool> {
    let goal = data.goals.iter_mut().find(|g| g.id == goal_id)?;
    goal.archived = !goal.archived;
    if goal.archived {
        goal.pinned = false;
    }
    Some(goal.archived)
}

pub struct DepositOutcome {
    pub goal_name: String,
    pub goal_just_completed: bool,
    pub level_up: bool,
    pub new_level: u32,
}

pub fn record_deposit(
    data: &mut SavingsData,
    goal_id: u64,
    amount: u64,
    note: &str,
    wallet: WalletKind,
    now: u64,
) -> Result<DepositOutcome, &'static str> {
    if amount == 0 || amount > MAX_RUPIAH {
        return Err("Nominalnya perlu antara Rp 1 hingga Rp 1.000T.");
    }
    let previous_total: u64 = data
        .goals
        .iter()
        .fold(0_u64, |acc, g| acc.saturating_add(g.saved));
    let previous_level = savings_level(previous_total);

    let (goal_name, goal_icon, was_complete, is_now_complete) = {
        let Some(goal) = data.goals.iter_mut().find(|g| g.id == goal_id) else {
            return Err("Pilih atau buat target dulu sebelum mulai nabung.");
        };
        if goal.archived {
            return Err("Target sudah diarsipkan. Pulihkan dulu jika ingin menyetor lagi.");
        }
        let was_complete = goal.saved >= goal.target;
        goal.saved = goal.saved.saturating_add(amount).min(MAX_RUPIAH);
        let is_now_complete = goal.saved >= goal.target;
        (
            goal.name.clone(),
            goal.icon.clone(),
            was_complete,
            is_now_complete,
        )
    };

    let entry_id = data.alloc_id();
    let clean_note = sanitize_text(note, 60);
    data.entries.push(Entry {
        id: entry_id,
        goal_name: goal_name.clone(),
        goal_id,
        target_goal_id: None,
        target_goal_name: String::new(),
        amount,
        created_at: now,
        icon: goal_icon,
        kind: EntryKind::Deposit,
        note: clean_note,
        wallet,
    });

    let new_total: u64 = data
        .goals
        .iter()
        .fold(0_u64, |acc, g| acc.saturating_add(g.saved));
    let new_level = savings_level(new_total);
    Ok(DepositOutcome {
        goal_name,
        goal_just_completed: !was_complete && is_now_complete,
        level_up: new_level > previous_level,
        new_level,
    })
}

pub fn record_withdrawal(
    data: &mut SavingsData,
    goal_id: u64,
    amount: u64,
    note: &str,
    wallet: WalletKind,
    now: u64,
) -> Result<(String, bool, u32), String> {
    if amount == 0 || amount > MAX_RUPIAH {
        return Err("Nominal pengeluaran tidak valid.".to_owned());
    }
    let previous_total: u64 = data
        .goals
        .iter()
        .fold(0_u64, |acc, g| acc.saturating_add(g.saved));
    let previous_level = savings_level(previous_total);

    let (goal_name, goal_icon) = {
        let Some(goal) = data.goals.iter_mut().find(|g| g.id == goal_id) else {
            return Err("Pilih target dulu sebelum mencatat pengeluaran.".to_owned());
        };
        if goal.locked {
            return Err(
                "Target ini sedang dikunci 🔒. Buka gembok dulu jika benar-benar perlu.".to_owned(),
            );
        }
        if amount > goal.saved {
            return Err(format!(
                "Saldo {} hanya {}.",
                goal.name,
                format_rupiah(goal.saved)
            ));
        }
        goal.saved -= amount;
        (goal.name.clone(), goal.icon.clone())
    };

    let entry_id = data.alloc_id();
    let clean_note = sanitize_text(note, 60);
    data.entries.push(Entry {
        id: entry_id,
        goal_name: goal_name.clone(),
        goal_id,
        target_goal_id: None,
        target_goal_name: String::new(),
        amount,
        created_at: now,
        icon: goal_icon,
        kind: EntryKind::Expense,
        note: clean_note,
        wallet,
    });

    let new_total: u64 = data
        .goals
        .iter()
        .fold(0_u64, |acc, g| acc.saturating_add(g.saved));
    let new_level = savings_level(new_total);
    Ok((goal_name, new_level < previous_level, new_level))
}

pub fn record_transfer(
    data: &mut SavingsData,
    from_goal_id: u64,
    to_goal_id: u64,
    amount: u64,
    note: &str,
    now: u64,
) -> Result<(String, String), String> {
    if from_goal_id == to_goal_id {
        return Err("Pilih target tujuan yang berbeda ya.".to_owned());
    }
    if amount == 0 || amount > MAX_RUPIAH {
        return Err("Nominal transfer tidak valid.".to_owned());
    }
    let Some(from_idx) = data.goals.iter().position(|g| g.id == from_goal_id) else {
        return Err("Target asal tidak ditemukan.".to_owned());
    };
    let Some(to_idx) = data.goals.iter().position(|g| g.id == to_goal_id) else {
        return Err("Target tujuan tidak ditemukan.".to_owned());
    };

    if data.goals[from_idx].locked {
        return Err(format!(
            "Target {} sedang dikunci 🔒. Buka kunci dulu untuk memindahkan dana.",
            data.goals[from_idx].name
        ));
    }
    if data.goals[to_idx].archived {
        return Err("Tidak bisa memindahkan saldo ke target yang sudah diarsipkan.".to_owned());
    }
    if amount > data.goals[from_idx].saved {
        return Err(format!(
            "Saldo {} hanya {}.",
            data.goals[from_idx].name,
            format_rupiah(data.goals[from_idx].saved)
        ));
    }

    data.goals[from_idx].saved -= amount;
    data.goals[to_idx].saved = data.goals[to_idx]
        .saved
        .saturating_add(amount)
        .min(MAX_RUPIAH);

    let from_name = data.goals[from_idx].name.clone();
    let to_name = data.goals[to_idx].name.clone();
    let to_icon = data.goals[to_idx].icon.clone();
    let entry_id = data.alloc_id();
    let clean_note = sanitize_text(note, 60);

    data.entries.push(Entry {
        id: entry_id,
        goal_name: from_name.clone(),
        goal_id: from_goal_id,
        target_goal_id: Some(to_goal_id),
        target_goal_name: to_name.clone(),
        amount,
        created_at: now,
        icon: to_icon,
        kind: EntryKind::Transfer,
        note: clean_note,
        wallet: WalletKind::Cash,
    });

    Ok((from_name, to_name))
}

pub fn delete_entry(data: &mut SavingsData, entry_id: u64) -> Result<(), &'static str> {
    let Some(pos) = data.entries.iter().position(|e| e.id == entry_id) else {
        return Err("Catatan transaksi tidak ditemukan.");
    };
    let entry = data.entries.remove(pos);

    match entry.kind {
        EntryKind::Deposit => {
            if let Some(goal) = find_goal_mut(&mut data.goals, entry.goal_id, &entry.goal_name) {
                goal.saved = goal.saved.saturating_sub(entry.amount);
            }
        }
        EntryKind::Expense => {
            if let Some(goal) = find_goal_mut(&mut data.goals, entry.goal_id, &entry.goal_name) {
                goal.saved = goal.saved.saturating_add(entry.amount).min(MAX_RUPIAH);
            }
        }
        EntryKind::Transfer => {
            if let Some(from_goal) = find_goal_mut(&mut data.goals, entry.goal_id, &entry.goal_name)
            {
                from_goal.saved = from_goal.saved.saturating_add(entry.amount).min(MAX_RUPIAH);
            }
            if let Some(to_goal) = find_goal_mut(
                &mut data.goals,
                entry.target_goal_id.unwrap_or(0),
                &entry.target_goal_name,
            ) {
                to_goal.saved = to_goal.saved.saturating_sub(entry.amount);
            }
        }
    }
    Ok(())
}

fn find_goal_mut<'a>(goals: &'a mut [Goal], id: u64, name: &str) -> Option<&'a mut Goal> {
    if id != 0
        && let Some(idx) = goals.iter().position(|g| g.id == id)
    {
        return goals.get_mut(idx);
    }
    goals.iter_mut().find(|g| g.name == name)
}

pub fn add_recurring_plan(
    data: &mut SavingsData,
    name: &str,
    goal_id: u64,
    amount: u64,
    wallet: WalletKind,
    freq: RecurrenceFreq,
    due_now: bool,
    now: u64,
) -> Result<u64, &'static str> {
    let clean_name = sanitize_text(name, 36);
    if clean_name.is_empty() {
        return Err("Nama rencana nabung perlu diisi.");
    }
    if amount == 0 || amount > MAX_RUPIAH {
        return Err("Nominal rencana tidak valid.");
    }
    if !data.goals.iter().any(|g| g.id == goal_id && !g.archived) {
        return Err("Pilih target aktif untuk rencana nabung ini.");
    }
    let id = data.alloc_id();
    let next_due_at = if due_now {
        now
    } else {
        now.saturating_add(freq.interval_secs())
    };
    data.recurring_plans.push(RecurringPlan {
        id,
        name: clean_name,
        goal_id,
        amount,
        wallet,
        freq,
        next_due_at,
        active: true,
    });
    Ok(id)
}

pub fn toggle_recurring_plan(data: &mut SavingsData, plan_id: u64) -> Option<bool> {
    let plan = data.recurring_plans.iter_mut().find(|p| p.id == plan_id)?;
    plan.active = !plan.active;
    Some(plan.active)
}

pub fn delete_recurring_plan(data: &mut SavingsData, plan_id: u64) -> Result<(), &'static str> {
    let Some(pos) = data.recurring_plans.iter().position(|p| p.id == plan_id) else {
        return Err("Rencana rutin tidak ditemukan.");
    };
    data.recurring_plans.remove(pos);
    Ok(())
}

pub fn due_recurring_plans(data: &SavingsData, now: u64) -> Vec<&RecurringPlan> {
    data.recurring_plans
        .iter()
        .filter(|p| {
            p.active
                && p.next_due_at <= now
                && data.goals.iter().any(|g| g.id == p.goal_id && !g.archived)
        })
        .collect()
}

fn advance_due_timestamp(current_due: u64, interval: u64, now: u64) -> u64 {
    let step = interval.max(86_400);
    let mut next = current_due.saturating_add(step);
    if next <= now {
        let behind = now - next;
        let jumps = (behind / step) + 1;
        next = next.saturating_add(jumps.saturating_mul(step));
    }
    next
}

pub fn execute_recurring_plan(
    data: &mut SavingsData,
    plan_id: u64,
    now: u64,
) -> Result<DepositOutcome, &'static str> {
    let Some(pos) = data.recurring_plans.iter().position(|p| p.id == plan_id) else {
        return Err("Rencana rutin tidak ditemukan.");
    };
    let (goal_id, amount, wallet, plan_name, interval, next_due) = {
        let p = &data.recurring_plans[pos];
        (
            p.goal_id,
            p.amount,
            p.wallet,
            p.name.clone(),
            p.freq.interval_secs(),
            p.next_due_at,
        )
    };
    let outcome = record_deposit(
        data,
        goal_id,
        amount,
        &format!("Rutin: {plan_name}"),
        wallet,
        now,
    )?;
    if let Some(plan) = data.recurring_plans.get_mut(pos) {
        plan.next_due_at = advance_due_timestamp(next_due, interval, now);
    }
    Ok(outcome)
}

pub fn skip_recurring_plan(
    data: &mut SavingsData,
    plan_id: u64,
    now: u64,
) -> Result<(), &'static str> {
    let Some(plan) = data.recurring_plans.iter_mut().find(|p| p.id == plan_id) else {
        return Err("Rencana rutin tidak ditemukan.");
    };
    plan.next_due_at = advance_due_timestamp(plan.next_due_at, plan.freq.interval_secs(), now);
    Ok(())
}

pub fn load_demo_data(data: &mut SavingsData, now: u64) {
    data.goals.clear();
    data.entries.clear();
    data.recurring_plans.clear();

    let g1 = data.alloc_id();
    let g2 = data.alloc_id();
    let g3 = data.alloc_id();

    data.goals.push(Goal {
        id: g1,
        name: "Dana Darurat".into(),
        icon: "🏥".into(),
        target: 1_500_000,
        saved: 875_000,
        accent_index: 1,
        pinned: true,
        locked: true,
        archived: false,
        created_at: now.saturating_sub(14 * 86_400),
        deadline_at: Some(now.saturating_add(45 * 86_400)),
    });
    data.goals.push(Goal {
        id: g2,
        name: "Liburan ke Bali".into(),
        icon: "✈️".into(),
        target: 3_000_000,
        saved: 1_250_000,
        accent_index: 3,
        pinned: false,
        locked: false,
        archived: false,
        created_at: now.saturating_sub(10 * 86_400),
        deadline_at: Some(now.saturating_add(90 * 86_400)),
    });
    data.goals.push(Goal {
        id: g3,
        name: "Headphone Baru".into(),
        icon: "🎁".into(),
        target: 450_000,
        saved: 450_000,
        accent_index: 5,
        pinned: false,
        locked: false,
        archived: false,
        created_at: now.saturating_sub(8 * 86_400),
        deadline_at: None,
    });

    let demo_entries = [
        (
            g1,
            "Dana Darurat",
            "🏥",
            350_000,
            6,
            EntryKind::Deposit,
            "Sisihan gaji",
            WalletKind::Bank,
        ),
        (
            g2,
            "Liburan ke Bali",
            "✈️",
            500_000,
            5,
            EntryKind::Deposit,
            "Bonus proyek",
            WalletKind::Bank,
        ),
        (
            g3,
            "Headphone Baru",
            "🎁",
            250_000,
            4,
            EntryKind::Deposit,
            "Tabungan akhir pekan",
            WalletKind::EWallet,
        ),
        (
            g2,
            "Liburan ke Bali",
            "✈️",
            750_000,
            3,
            EntryKind::Deposit,
            "Tabungan rutin",
            WalletKind::Investment,
        ),
        (
            g1,
            "Dana Darurat",
            "🏥",
            75_000,
            2,
            EntryKind::Expense,
            "Vitamin & obat",
            WalletKind::Cash,
        ),
        (
            g3,
            "Headphone Baru",
            "🎁",
            200_000,
            1,
            EntryKind::Deposit,
            "Target tuntas!",
            WalletKind::EWallet,
        ),
        (
            g1,
            "Dana Darurat",
            "🏥",
            10_000,
            0,
            EntryKind::Deposit,
            "Misi harian",
            WalletKind::Cash,
        ),
    ];

    for (gid, gname, icon, amount, days_ago, kind, note, wallet) in demo_entries {
        let id = data.alloc_id();
        data.entries.push(Entry {
            id,
            goal_name: gname.to_owned(),
            goal_id: gid,
            target_goal_id: None,
            target_goal_name: String::new(),
            amount,
            created_at: now.saturating_sub(days_ago * 86_400 + 3600),
            icon: icon.to_owned(),
            kind,
            note: note.to_owned(),
            wallet,
        });
    }

    let p1 = data.alloc_id();
    data.recurring_plans.push(RecurringPlan {
        id: p1,
        name: "Sisih Mingguan Darurat".into(),
        goal_id: g1,
        amount: 50_000,
        wallet: WalletKind::Bank,
        freq: RecurrenceFreq::Weekly,
        next_due_at: now.saturating_sub(60),
        active: true,
    });
}

pub fn resolve_distinct_index(chosen: usize, other: usize, count: usize) -> usize {
    if count >= 2 && chosen == other {
        (chosen + 1) % count
    } else {
        other.min(count.saturating_sub(1))
    }
}

pub fn challenge_spec(mode: u8) -> (&'static str, u32, u64) {
    match mode % 3 {
        0 => ("7 Hari Bertahap", 7, 140_000),
        1 => ("14 Hari Koin Rutin", 14, 140_000),
        _ => ("30 Hari Disiplin", 30, 600_000),
    }
}

pub fn challenge_step_amount(mode: u8, step_index: u32) -> u64 {
    let (_, total_steps, _) = challenge_spec(mode);
    let idx = step_index.min(total_steps.saturating_sub(1));
    match mode % 3 {
        0 => (idx as u64 + 1) * 5_000,
        1 => 10_000,
        _ => 20_000,
    }
}

pub fn challenge_saved_so_far(mode: u8, completed_steps: u32) -> u64 {
    let (_, total_steps, _) = challenge_spec(mode);
    let done = completed_steps.min(total_steps);
    (0..done).fold(0_u64, |acc, idx| {
        acc.saturating_add(challenge_step_amount(mode, idx))
    })
}

pub fn set_or_reset_challenge(data: &mut SavingsData, mode: u8, reset: bool) {
    let clean_mode = mode % 3;
    if reset || data.challenge.mode != clean_mode {
        data.challenge.mode = clean_mode;
        data.challenge.completed_steps = 0;
    }
}

pub fn stamp_challenge(
    data: &mut SavingsData,
    goal_id: u64,
    wallet: WalletKind,
    now: u64,
) -> Result<(DepositOutcome, u64, bool), &'static str> {
    let mode = data.challenge.mode % 3;
    let (title, total_steps, _) = challenge_spec(mode);
    if data.challenge.completed_steps >= total_steps {
        return Err("Tantangan sudah tuntas! Klik Ulang untuk mulai putaran baru 🎉");
    }
    let step = data.challenge.completed_steps;
    let amount = challenge_step_amount(mode, step);
    let note = format!("Tantangan {title} (#{})", step + 1);
    let outcome = record_deposit(data, goal_id, amount, &note, wallet, now)?;
    data.challenge.completed_steps = (step + 1).min(total_steps);
    data.challenge.goal_id = goal_id;
    let finished = data.challenge.completed_steps >= total_steps;
    Ok((outcome, amount, finished))
}

pub fn simulate_goal_plan(
    target: u64,
    saved: u64,
    deadline_choice: i32,
    daily_mission: u64,
) -> String {
    if target == 0 {
        return "Masukkan nominal target untuk simulasi cicilan nabung ✨".to_owned();
    }
    let rem = target.saturating_sub(saved);
    if rem == 0 {
        return "Target sudah tercapai 100%! 🎉".to_owned();
    }
    let days_opt: Option<u64> = match deadline_choice {
        1 => Some(30),
        2 => Some(90),
        3 => Some(180),
        4 => Some(365),
        _ => None,
    };
    if let Some(days) = days_opt {
        let daily = rem.div_ceil(days);
        let weeks = (days / 7).max(1);
        let weekly = rem.div_ceil(weeks);
        return format!(
            "Simulasi: {}/hari · {}/minggu ({days} hari)",
            format_compact_rupiah(daily),
            format_compact_rupiah(weekly)
        );
    }
    let pace = daily_mission.max(5_000);
    let est_days = rem.div_ceil(pace);
    format!(
        "Dengan {}/hari, tercapai dalam ~{est_days} hari 🌱",
        format_compact_rupiah(pace)
    )
}

pub fn projected_monthly_saving(entries: &[Entry], now_secs: u64) -> u64 {
    let cutoff = now_secs.saturating_sub(30 * 86_400);
    entries
        .iter()
        .filter(|e| {
            e.kind == EntryKind::Deposit && e.created_at >= cutoff && e.created_at <= now_secs
        })
        .fold(0_u64, |acc, e| acc.saturating_add(e.amount))
}

pub fn reset_all_data(data: &mut SavingsData) {
    data.goals.clear();
    data.entries.clear();
    data.recurring_plans.clear();
    data.challenge = SavingsChallenge::default();
}

fn contains_secret_or_promo_noise(lower: &str) -> bool {
    const BLOCKED: &[&str] = &[
        "otp",
        "kode rahasia",
        "kode verifikasi",
        "verification code",
        "jangan berikan",
        "jangan bagikan",
        "kata sandi",
        "password",
        "passcode",
        "kode pin",
        "pin anda",
        "kode keamanan",
        "cvv",
        "berlaku selama",
        "promo",
        "diskon",
        "cashback",
        "voucher",
        "kupon",
        "gratis ongkir",
        "flash sale",
        "klaim",
        "hadiah",
        "reward",
        "koin",
        "tukar poin",
        "poinku",
        "check-in",
        "checkin",
        "shopee live",
        "live sale",
        "live streaming",
        "keranjang",
        "checkout",
        "pesanan",
        "paket",
        "kurir",
        "sedang dikirim",
        "pengiriman barang",
        "no. resi",
        "pinjaman",
        "paylater",
        "spaylater",
        "gopaylater",
        "dana cicil",
        "ajukan",
        "limit hingga",
        "limit kredit",
        "aktivasi",
        "aktifkan",
        "cicilan mulai",
        "bunga rendah",
        "hingga rp",
        "s.d ",
        "s/d ",
        "s.d.",
        "sampai dengan",
        "belum dibayar",
        "menunggu pembayaran",
        "segera bayar",
        "batas pembayaran",
        "jatuh tempo",
        "jangan lupa bayar",
        "virtual account dibuat",
        "kode bayar",
        "kode pembayaran",
        "gagal",
        "dibatalkan",
        "tidak berhasil",
        "ditolak",
        "kedaluwarsa",
        "expired",
    ];
    BLOCKED.iter().any(|k| lower.contains(k))
}

fn has_completed_tx_cue(lower: &str) -> bool {
    const COMPLETED: &[&str] = &[
        "berhasil",
        "sukses",
        "successful",
        "telah diterima",
        "diterima",
        "uang masuk",
        "dana masuk",
        "saldo masuk",
        "transfer masuk",
        "kiriman uang",
        "kamu menerima",
        "anda menerima",
        "terima uang",
        "terima saldo",
        "telah dikirim",
        "terkirim",
        "telah dibayar",
        "pembayaran qris",
        "mutasi",
        "kredit",
        "debit",
        "dikredit",
        "didebet",
        "didebit",
        "cr ",
        "db ",
        "pencairan",
    ];
    COMPLETED.iter().any(|k| lower.contains(k))
}

fn contains_word_ascii(haystack: &str, needle: &str) -> bool {
    let mut start = 0_usize;
    while let Some(rel) = haystack[start..].find(needle) {
        let idx = start + rel;
        let end = idx + needle.len();
        let before_ok = idx == 0
            || !haystack[..idx]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric());
        let after_ok = end == haystack.len()
            || !haystack[end..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn institution_key_for(pkg: &str, app_name: &str) -> &'static str {
    let both = format!("{} {}", pkg.to_lowercase(), app_name.to_lowercase());
    if both.contains("shopeepay") || both.contains("shopee") {
        "shopeepay"
    } else if both.contains("gopay") || both.contains("gojek") {
        "gopay"
    } else if both.contains("dana") {
        "dana"
    } else if both.contains("ovo") {
        "ovo"
    } else if both.contains("linkaja") {
        "linkaja"
    } else if both.contains("flip") {
        "flip"
    } else if both.contains("astrapay") {
        "astrapay"
    } else if both.contains("doku") {
        "doku"
    } else if both.contains("isaku") || both.contains("i.saku") {
        "isaku"
    } else if both.contains("blu") || both.contains("bcadigital") || both.contains("bca digital") {
        "blu"
    } else if both.contains("sakuku") {
        "sakuku"
    } else if both.contains("bca") {
        "bca"
    } else if both.contains("jago") {
        "jago"
    } else if both.contains("livin") || both.contains("mandiri") {
        "mandiri"
    } else if both.contains("brimo") || both.contains("bri") {
        "bri"
    } else if both.contains("wondr") || both.contains("bni") {
        "bni"
    } else if both.contains("seabank") {
        "seabank"
    } else if both.contains("byond") || both.contains("bsi") {
        "bsi"
    } else if both.contains("bnc") || both.contains("neobank") {
        "bnc"
    } else if both.contains("jenius") {
        "jenius"
    } else if both.contains("cimb") || both.contains("octo") {
        "cimb"
    } else if both.contains("permata") {
        "permata"
    } else if both.contains("superbank") {
        "superbank"
    } else if both.contains("saqu") {
        "saqu"
    } else if both.contains("allo") {
        "allobank"
    } else if both.contains("ocbc") {
        "ocbc"
    } else if both.contains("btn") || both.contains("bale") {
        "btn"
    } else if both.contains("bibit") {
        "bibit"
    } else if both.contains("bareksa") {
        "bareksa"
    } else if both.contains("ajaib") {
        "ajaib"
    } else if both.contains("stockbit") {
        "stockbit"
    } else if both.contains("pluang") {
        "pluang"
    } else {
        ""
    }
}

fn detect_counterparty_brand(
    raw_text: &str,
    lower_text: &str,
    source_key: &str,
) -> Option<(&'static str, &'static str, bool)> {
    // Disambiguate "DANA" (wallet) vs lowercase "dana" (generic Indonesian "funds").
    let mentions_dana_wallet = contains_word_ascii(raw_text, "DANA")
        || [
            "ke dana",
            "top up dana",
            "top-up dana",
            "topup dana",
            "saldo dana",
            "akun dana",
            "dompet dana",
            "via dana",
            "dari dana",
        ]
        .iter()
        .any(|p| contains_word_ascii(lower_text, p));

    if source_key != "dana" && mentions_dana_wallet {
        let from_source = contains_word_ascii(lower_text, "dari dana")
            || contains_word_ascii(lower_text, "via dana")
            || contains_word_ascii(lower_text, "from dana");
        return Some(("dana", "DANA", from_source));
    }

    const BRANDS: &[(&str, &str, &str)] = &[
        ("shopeepay", "ShopeePay", "shopeepay"),
        ("gopay", "GoPay", "gopay"),
        ("ovo", "OVO", "ovo"),
        ("linkaja", "LinkAja", "linkaja"),
        ("seabank", "SeaBank", "seabank"),
        ("bank jago", "Bank Jago", "jago"),
        ("jago", "Bank Jago", "jago"),
        ("bca digital", "blu", "blu"),
        ("blu", "blu", "blu"),
        ("sakuku", "Sakuku", "sakuku"),
        ("mybca", "myBCA", "bca"),
        ("bca mobile", "BCA", "bca"),
        ("klikbca", "BCA", "bca"),
        ("bca", "BCA", "bca"),
        ("livin", "Mandiri", "mandiri"),
        ("mandiri", "Mandiri", "mandiri"),
        ("brimo", "BRI", "bri"),
        ("bri", "BRI", "bri"),
        ("wondr", "BNI", "bni"),
        ("bni", "BNI", "bni"),
        ("byond", "BSI", "bsi"),
        ("bsi", "BSI", "bsi"),
        ("neobank", "neobank", "bnc"),
        ("jenius", "Jenius", "jenius"),
        ("octo mobile", "CIMB Niaga", "cimb"),
        ("cimb", "CIMB Niaga", "cimb"),
        ("permatame", "PermataBank", "permata"),
        ("permata", "PermataBank", "permata"),
        ("superbank", "Superbank", "superbank"),
        ("bank saqu", "Bank Saqu", "saqu"),
        ("allo bank", "Allo Bank", "allobank"),
        ("allobank", "Allo Bank", "allobank"),
        ("ocbc", "OCBC", "ocbc"),
        ("flip", "Flip", "flip"),
        ("astrapay", "AstraPay", "astrapay"),
        ("doku", "DOKU", "doku"),
        ("isaku", "i.saku", "isaku"),
        ("bibit", "Bibit", "bibit"),
        ("bareksa", "Bareksa", "bareksa"),
        ("stockbit", "Stockbit", "stockbit"),
        ("pluang", "Pluang", "pluang"),
    ];

    for &(kw, display, key) in BRANDS {
        if key == source_key || key.is_empty() {
            continue;
        }
        if contains_word_ascii(lower_text, kw) {
            let from_kw = [
                format!("dari {kw}"),
                format!("via {kw}"),
                format!("from {kw}"),
            ];
            let is_source_ref = from_kw.iter().any(|p| contains_word_ascii(lower_text, p));
            return Some((key, display, is_source_ref));
        }
    }
    None
}

fn parse_idr_token(token: &str) -> Option<u64> {
    let trimmed = token.trim_end_matches('-').trim_end_matches(['.', ',']);
    if trimmed.is_empty() {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let without_cents = if bytes.len() >= 4
        && (bytes[bytes.len() - 3] == b',' || bytes[bytes.len() - 3] == b'.')
        && bytes[bytes.len() - 2].is_ascii_digit()
        && bytes[bytes.len() - 1].is_ascii_digit()
        && bytes[bytes.len() - 4].is_ascii_digit()
    {
        &trimmed[..bytes.len() - 3]
    } else {
        trimmed
    };

    let digits: String = without_cents
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() || digits.len() > 15 {
        return None;
    }
    let val = digits.parse::<u64>().ok()?;
    if (1_000..=MAX_RUPIAH).contains(&val) {
        Some(val)
    } else {
        None
    }
}

fn extract_idr_amount(text: &str) -> Option<u64> {
    let bytes = text.as_bytes();
    let mut i = 0_usize;
    while i < bytes.len() {
        let matched_len = if i + 3 <= bytes.len() && bytes[i..i + 3].eq_ignore_ascii_case(b"idr") {
            3
        } else if i + 2 <= bytes.len() && bytes[i..i + 2].eq_ignore_ascii_case(b"rp") {
            2
        } else {
            0
        };

        if matched_len > 0 && (i == 0 || !bytes[i - 1].is_ascii_alphabetic()) {
            let mut j = i + matched_len;
            if j < bytes.len() && bytes[j] == b'.' {
                j += 1;
            }
            while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'+' || bytes[j] == b'-') {
                j += 1;
            }
            let start = j;
            while j < bytes.len()
                && (bytes[j].is_ascii_digit()
                    || bytes[j] == b'.'
                    || bytes[j] == b','
                    || bytes[j] == b'-')
            {
                if bytes[j] == b'-' && (j == start || bytes[j - 1] != b',') {
                    break;
                }
                j += 1;
            }
            if j > start
                && let Some(token) = text.get(start..j)
                && let Some(val) = parse_idr_token(token)
            {
                return Some(val);
            }
            i += matched_len;
            continue;
        }
        i += 1;
    }
    None
}

fn redact_long_digits(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            run.push(ch);
        } else {
            if !run.is_empty() {
                if run.len() >= 10 {
                    out.push_str("••••");
                } else {
                    out.push_str(&run);
                }
                run.clear();
            }
            out.push(ch);
        }
    }
    if !run.is_empty() {
        if run.len() >= 10 {
            out.push_str("••••");
        } else {
            out.push_str(&run);
        }
    }
    out
}

/// Parses an Android bank or e-wallet notification event into a confirmation candidate.
pub fn parse_bank_notification(ev: &RawNotificationEvent) -> Option<ParsedBankTx> {
    let title = ev.title.trim();
    let body = ev.body.trim();
    let combined = match (title.is_empty(), body.is_empty()) {
        (true, true) => return None,
        (true, false) => body.to_owned(),
        (false, true) => title.to_owned(),
        (false, false) => format!("{title} — {body}"),
    };
    let lower = combined.to_lowercase();
    if contains_secret_or_promo_noise(&lower) {
        return None;
    }
    if !has_completed_tx_cue(&lower) {
        return None;
    }

    let amount = extract_idr_amount(&combined)
        .or_else(|| (ev.amount >= 1_000 && ev.amount <= MAX_RUPIAH).then_some(ev.amount))?;

    let incoming_cue = [
        "masuk",
        "diterima",
        "menerima",
        "terima saldo",
        "terima uang",
        "top up berhasil",
        "top-up berhasil",
        "isi saldo",
        "kiriman",
        "kredit",
        "dikredit",
        "cr ",
        "pencairan",
        "bunga",
    ]
    .iter()
    .any(|k| lower.contains(k));
    let outgoing_cue = [
        "pembayaran",
        "bayar ",
        "qris",
        "berhasil dikirim",
        "transfer keluar",
        "tarik tunai",
        "debit",
        "didebet",
        "didebit",
        "db ",
        "tagihan",
    ]
    .iter()
    .any(|k| lower.contains(k));
    let mut is_incoming = incoming_cue && !outgoing_cue;

    let mut app_name = if ev.app_name.trim().is_empty() {
        "Bank / E-Wallet".to_owned()
    } else {
        ev.app_name.trim().to_owned()
    };
    let mut target_app = ev.target_app.trim().to_owned();
    let mut is_transfer = ev.tx_kind == "transfer" && !target_app.is_empty();

    if !is_transfer {
        let src_key = institution_key_for(&ev.pkg, &app_name);
        if let Some((_, brand_label, is_source_ref)) =
            detect_counterparty_brand(&combined, &lower, src_key)
        {
            if is_source_ref && is_incoming {
                target_app = app_name.clone();
                app_name = brand_label.to_owned();
                is_transfer = true;
            } else {
                target_app = brand_label.to_owned();
                is_transfer = true;
                is_incoming = false;
            }
        }
    } else if ev.tx_kind == "deposit" {
        is_incoming = true;
    } else if ev.tx_kind == "expense" {
        is_incoming = false;
    }

    let collapsed: String = redact_long_digits(&combined)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let summary: String = collapsed.chars().take(88).collect();

    Some(ParsedBankTx {
        id: ev.id.clone(),
        app_name,
        target_app,
        wallet: WalletKind::from_index(ev.wallet_index),
        amount,
        is_incoming,
        is_transfer,
        summary,
        ts_secs: ev.ts_secs,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn parses_and_formats_rupiah_and_large_u64() {
        assert_eq!(parse_rupiah_input("25000"), Some(25_000));
        assert_eq!(parse_rupiah_input("Rp 25.000"), Some(25_000));
        assert_eq!(parse_rupiah_input("5000000000"), Some(5_000_000_000));
        assert_eq!(parse_rupiah_input("99999999999999999999"), None);
        assert_eq!(format_rupiah(5_000_000_000), "Rp 5.000.000.000");
        assert_eq!(format_compact_rupiah(1_500_000_000), "Rp 1,5M");
    }

    #[test]
    fn loads_legacy_json_and_normalizes_ids() {
        let legacy = r#"{
            "goals": [
                { "name": "Laptop", "icon": "💻", "target": 5000000, "saved": 100000 }
            ],
            "entries": [
                { "goal_name": "Laptop", "amount": 100000, "created_at": 1700000000 }
            ],
            "profile_name": "Budi",
            "animations_enabled": false,
            "dark_mode": true
        }"#;
        let mut data: SavingsData = serde_json::from_str(legacy).expect("legacy json");
        data.normalize_ids();
        assert_eq!(data.profile_name, "Budi");
        assert_eq!(data.effective_performance_tier(), 0);
        assert!(data.dark_mode);
        assert!(!data.goals[0].locked);
        assert!(!data.goals[0].archived);
        assert_eq!(data.entries[0].wallet, WalletKind::Cash);
        assert_eq!(data.entries[0].goal_id, data.goals[0].id);
    }

    #[test]
    fn locked_goal_blocks_withdrawal_and_transfer_until_unlocked() {
        let mut data = SavingsData::default();
        let now = 1_750_000_000;
        let g1 = add_goal(&mut data, "Darurat", 1_000_000, "🏥", 1, 0, now).unwrap();
        let g2 = add_goal(&mut data, "Trip", 1_000_000, "✈️", 3, 0, now).unwrap();
        record_deposit(&mut data, g1, 500_000, "Awal", WalletKind::Bank, now).unwrap();

        assert_eq!(toggle_lock_goal(&mut data, g1), Some(true));
        assert!(record_withdrawal(&mut data, g1, 50_000, "Jajan", WalletKind::Cash, now).is_err());
        assert!(record_transfer(&mut data, g1, g2, 50_000, "Geser", now).is_err());

        assert_eq!(toggle_lock_goal(&mut data, g1), Some(false));
        assert!(record_withdrawal(&mut data, g1, 50_000, "Darurat", WalletKind::Bank, now).is_ok());
        assert_eq!(data.goals[0].saved, 450_000);
    }

    #[test]
    fn recurring_plan_execute_and_skip_advance_schedule() {
        let mut data = SavingsData::default();
        let now = 1_750_000_000;
        let g1 = add_goal(&mut data, "Motor", 10_000_000, "🚗", 2, 0, now).unwrap();
        let p1 = add_recurring_plan(
            &mut data,
            "Nabung Mingguan",
            g1,
            100_000,
            WalletKind::EWallet,
            RecurrenceFreq::Weekly,
            true,
            now,
        )
        .unwrap();

        assert_eq!(due_recurring_plans(&data, now).len(), 1);
        execute_recurring_plan(&mut data, p1, now).unwrap();
        assert_eq!(data.goals[0].saved, 100_000);
        assert_eq!(due_recurring_plans(&data, now).len(), 0);
        assert!(data.recurring_plans[0].next_due_at > now);

        let future = data.recurring_plans[0].next_due_at + 10;
        assert_eq!(due_recurring_plans(&data, future).len(), 1);
        skip_recurring_plan(&mut data, p1, future).unwrap();
        assert_eq!(due_recurring_plans(&data, future).len(), 0);
    }

    #[test]
    fn wallet_breakdown_and_archive_work() {
        let mut data = SavingsData::default();
        let now = 1_750_000_000;
        let g1 = add_goal(&mut data, "Kamera", 500_000, "🎁", 0, 0, now).unwrap();
        let g2 = add_goal(&mut data, "Cadangan", 1_000_000, "🏥", 1, 0, now).unwrap();

        record_deposit(&mut data, g1, 500_000, "", WalletKind::Bank, now).unwrap();
        record_deposit(&mut data, g2, 200_000, "", WalletKind::EWallet, now).unwrap();

        let stats = wallet_breakdown(&data);
        assert_eq!(stats[1].net_amount, 500_000);
        assert_eq!(stats[2].net_amount, 200_000);

        toggle_archive_goal(&mut data, g1);
        let analytics = compute_analytics(&data, Local::now());
        assert_eq!(analytics.total_saved, 200_000);
        assert_eq!(analytics.lifetime_saved, 700_000);
        assert_eq!(analytics.archived_goals, 1);
    }

    #[test]
    fn store_crash_recovery_backup_restore_preserves_pin_and_csv_escapes() {
        let base = std::env::temp_dir().join(format!("saku_test_{}", now_seconds()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let db_path = base.join("savings.json");
        let export_dir = base.join("backups");

        let (mut store, recovered) = Store::load(db_path.clone());
        assert!(!recovered);
        let g1 = add_goal(&mut store.data, "=HACK", 500_000, "🌻", 0, 0, 1000).unwrap();
        record_deposit(
            &mut store.data,
            g1,
            100_000,
            "=CMD()",
            WalletKind::Bank,
            1000,
        )
        .unwrap();
        store.save().unwrap();
        // Second save produces `.json.bak`
        record_deposit(
            &mut store.data,
            g1,
            50_000,
            "Normal",
            WalletKind::Cash,
            1001,
        )
        .unwrap();
        store.save().unwrap();

        let backup_path = store.export_backup(&export_dir).unwrap();
        let csv_path = store.export_csv(&export_dir).unwrap();
        let csv_text = fs::read_to_string(&csv_path).unwrap();
        assert!(csv_text.contains("\"'=HACK\""));
        assert!(csv_text.contains("\"'=CMD()\""));

        // Corrupt primary file and verify automatic recovery from .bak
        fs::write(&db_path, b"{corrupt json!!!").unwrap();
        let (mut recovered_store, was_recovered) = Store::load(db_path.clone());
        assert!(was_recovered);
        assert_eq!(recovered_store.data.goals.len(), 1);

        // Set PIN (encrypts vault), then restore old plaintext backup -> PIN must be preserved & data encrypted!
        recovered_store.enable_or_change_pin(None, "1357").unwrap();
        let salt = recovered_store.data.pin_salt.clone();
        let hash = recovered_store.data.pin_hash.clone();

        let bname = backup_path.file_name().unwrap().to_str().unwrap();
        recovered_store.restore_backup(&export_dir, bname).unwrap();
        assert_eq!(recovered_store.data.pin_salt, salt);
        assert_eq!(recovered_store.data.pin_hash, hash);
        assert!(
            recovered_store
                .restore_backup(&export_dir, "../evil.json")
                .is_err()
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn encrypted_vault_hides_plaintext_on_disk_and_blocks_tamper() {
        let base = std::env::temp_dir().join(format!("saku_vault_test_{}", now_seconds()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let db_path = base.join("savings.json");
        let export_dir = base.join("backups");

        let (mut store, _) = Store::load(db_path.clone());
        let g1 = add_goal(
            &mut store.data,
            "Dana Rahasia 999",
            5_000_000,
            "🏥",
            1,
            0,
            2000,
        )
        .unwrap();
        record_deposit(
            &mut store.data,
            g1,
            1_250_000,
            "Bonus Rahasia",
            WalletKind::Bank,
            2000,
        )
        .unwrap();
        store.enable_or_change_pin(None, "258049").unwrap();

        let backup_path = store.export_backup(&export_dir).unwrap();

        // Plaintext goal name and note must NOT appear anywhere on disk!
        let disk_text = fs::read_to_string(&db_path).unwrap();
        assert!(!disk_text.contains("Dana Rahasia 999"));
        assert!(!disk_text.contains("Bonus Rahasia"));
        assert!(disk_text.contains("chacha20-poly1305"));
        let backup_text = fs::read_to_string(&backup_path).unwrap();
        assert!(!backup_text.contains("Dana Rahasia 999"));

        // Fresh load starts locked with zero sensitive items in RAM.
        let (mut locked_store, _) = Store::load(db_path.clone());
        assert!(locked_store.is_pin_enabled());
        assert!(locked_store.is_vault_locked());
        assert!(locked_store.data.goals.is_empty());
        assert!(locked_store.data.entries.is_empty());

        // Wrong PIN fails and increments attempt counter persistently without wiping ciphertext.
        assert!(locked_store.unlock_with_pin("999999", 2100).is_err());
        assert_eq!(locked_store.data.pin_failed_attempts, 1);

        // Correct PIN unlocks and restores all goals and entries.
        locked_store.unlock_with_pin("258049", 2105).unwrap();
        assert!(!locked_store.is_vault_locked());
        assert_eq!(locked_store.data.goals.len(), 1);
        assert_eq!(locked_store.data.goals[0].name, "Dana Rahasia 999");
        assert_eq!(locked_store.data.goals[0].saved, 1_250_000);

        // Lock wipes RAM immediately.
        locked_store.lock_vault();
        assert!(locked_store.is_vault_locked());
        assert!(locked_store.data.goals.is_empty());

        // Tampering ciphertext is rejected cleanly by Poly1305.
        let mut tampered_env: VaultEnvelope =
            serde_json::from_str(&fs::read_to_string(&db_path).unwrap()).unwrap();
        let mut ct = hex_decode(&tampered_env.ciphertext_hex).unwrap();
        ct[0] ^= 0xff;
        tampered_env.ciphertext_hex = hex_encode(&ct);
        fs::write(&db_path, serde_json::to_vec_pretty(&tampered_env).unwrap()).unwrap();
        let (mut tampered_store, _) = Store::load(db_path.clone());
        assert!(tampered_store.unlock_with_pin("258049", 2200).is_err());

        // Disabling PIN after unlocking writes plaintext cleanly.
        locked_store.unlock_with_pin("258049", 2210).unwrap();
        locked_store.disable_pin("258049").unwrap();
        assert!(!locked_store.is_pin_enabled());
        assert!(
            fs::read_to_string(&db_path)
                .unwrap()
                .contains("Dana Rahasia 999")
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn streak_weekly_chart_and_badges_work() {
        let now_dt = Local.with_ymd_and_hms(2026, 12, 9, 10, 0, 0).unwrap();
        let now_ts = now_dt.timestamp() as u64;
        let mut data = SavingsData::default();
        load_demo_data(&mut data, now_ts);

        let streak = saving_streak(&data.entries, now_dt);
        assert_eq!(streak, 2);
        assert_eq!(best_saving_streak(&data.entries), 4);

        let week = weekly_breakdown(&data.entries, now_dt);
        assert_eq!(week.len(), 7);
        assert!(week[2].is_today);
        assert_eq!(week[2].saved_amount, 10_000);
        assert_eq!(week[1].saved_amount, 200_000);

        let badges = compute_badges(&data, now_dt);
        assert_eq!(badges.len(), 8);
        assert!(
            badges
                .iter()
                .find(|b| b.title == "Langkah Pertama")
                .unwrap()
                .unlocked
        );
        assert!(
            badges
                .iter()
                .find(|b| b.title == "Klub Sejuta")
                .unwrap()
                .unlocked
        );
    }

    #[test]
    fn resolve_distinct_index_prevents_transfer_self_collision() {
        assert_eq!(resolve_distinct_index(0, 0, 3), 1);
        assert_eq!(resolve_distinct_index(2, 2, 3), 0);
        assert_eq!(resolve_distinct_index(0, 2, 3), 2);
        assert_eq!(resolve_distinct_index(1, 0, 2), 0);
        assert_eq!(resolve_distinct_index(0, 0, 1), 0);
        assert_eq!(resolve_distinct_index(0, 5, 3), 2);
    }

    #[test]
    fn archived_goal_excludes_recurring_plan_from_due_list() {
        let mut data = SavingsData::default();
        let now = 1_750_000_000;
        let g1 = add_goal(&mut data, "Tabungan Liburan", 2_000_000, "✈️", 0, 0, now).unwrap();
        let pid = add_recurring_plan(
            &mut data,
            "Sisih Liburan",
            g1,
            50_000,
            WalletKind::Bank,
            RecurrenceFreq::Weekly,
            true,
            now,
        )
        .unwrap();
        assert_eq!(due_recurring_plans(&data, now).len(), 1);

        toggle_archive_goal(&mut data, g1);
        assert_eq!(due_recurring_plans(&data, now).len(), 0);
        assert!(execute_recurring_plan(&mut data, pid, now).is_err());
    }

    #[test]
    fn cross_device_encrypted_backup_import_works_with_backup_pin() {
        let base = std::env::temp_dir().join(format!("saku_xdev_test_{}", now_seconds()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let dir_a = base.join("device_a");
        let dir_b = base.join("device_b");
        let exp_b = base.join("exports_b");
        fs::create_dir_all(&dir_a).unwrap();
        fs::create_dir_all(&dir_b).unwrap();

        let (mut store_a, _) = Store::load(dir_a.join("savings.json"));
        let g1 = add_goal(
            &mut store_a.data,
            "Dana HP Lama",
            2_500_000,
            "📱",
            3,
            0,
            10_000,
        )
        .unwrap();
        record_deposit(
            &mut store_a.data,
            g1,
            750_000,
            "Transfer lama",
            WalletKind::Bank,
            10_000,
        )
        .unwrap();
        store_a.enable_or_change_pin(None, "258049").unwrap();
        let exported = store_a.export_payload_string().unwrap();

        // Device B has a DIFFERENT PIN ("804219") and imports Device A's encrypted backup.
        let (mut store_b, _) = Store::load(dir_b.join("savings.json"));
        store_b.enable_or_change_pin(None, "804219").unwrap();

        assert_eq!(
            store_b.import_payload_str(&exp_b, &exported, None).unwrap(),
            ImportOutcome::NeedsBackupPin
        );
        assert!(
            store_b
                .import_payload_str(&exp_b, &exported, Some("999999"))
                .is_err()
        );

        let outcome = store_b
            .import_payload_str(&exp_b, &exported, Some("258049"))
            .unwrap();
        assert_eq!(
            outcome,
            ImportOutcome::Imported {
                goals: 1,
                entries: 1
            }
        );
        assert_eq!(store_b.data.goals[0].name, "Dana HP Lama");
        assert_eq!(store_b.data.goals[0].saved, 750_000);

        // Device B's own PIN ("804219") must still unlock Device B!
        store_b.lock_vault();
        assert!(store_b.unlock_with_pin("258049", 20_000).is_err());
        store_b.unlock_with_pin("804219", 20_050).unwrap();

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn savings_challenge_and_goal_simulation_work() {
        let mut data = SavingsData::default();
        let now = 1_750_000_000;
        let g1 = add_goal(&mut data, "Tabungan Kilat", 500_000, "🌻", 0, 0, now).unwrap();

        assert_eq!(challenge_spec(0), ("7 Hari Bertahap", 7, 140_000));
        assert_eq!(challenge_step_amount(0, 0), 5_000);
        assert_eq!(challenge_step_amount(0, 6), 35_000);
        assert_eq!(challenge_saved_so_far(0, 7), 140_000);

        for step in 0..7 {
            let (_, amt, finished) =
                stamp_challenge(&mut data, g1, WalletKind::Cash, now + step as u64).unwrap();
            assert_eq!(amt, (step as u64 + 1) * 5_000);
            assert_eq!(finished, step == 6);
        }
        assert_eq!(data.goals[0].saved, 140_000);
        assert!(stamp_challenge(&mut data, g1, WalletKind::Cash, now + 10).is_err());

        set_or_reset_challenge(&mut data, 1, true);
        assert_eq!(data.challenge.mode, 1);
        assert_eq!(data.challenge.completed_steps, 0);

        let sim_90 = simulate_goal_plan(3_000_000, 0, 2, 10_000);
        assert!(sim_90.contains("Simulasi:") && sim_90.contains("90 hari"));
        let sim_done = simulate_goal_plan(500_000, 500_000, 1, 10_000);
        assert!(sim_done.contains("100%"));
    }

    #[test]
    fn bank_notification_parser_extracts_indonesian_formats_and_blocks_otp() {
        let bca = RawNotificationEvent {
            id: "1".into(),
            pkg: "com.bca.mybca.omni.android".into(),
            app_name: "myBCA".into(),
            wallet_index: 1,
            title: "Transaksi Masuk".into(),
            body: "Transfer Rp 1.250.000,00 dari rek 123456789012 berhasil diterima.".into(),
            ts_secs: 1_750_000_000,
            ..Default::default()
        };
        let parsed_bca = parse_bank_notification(&bca).unwrap();
        assert_eq!(parsed_bca.amount, 1_250_000);
        assert!(parsed_bca.is_incoming);
        assert_eq!(parsed_bca.wallet, WalletKind::Bank);
        assert!(!parsed_bca.summary.contains("123456789012"));
        assert!(parsed_bca.summary.contains("••••"));

        let jago = RawNotificationEvent {
            id: "2".into(),
            app_name: "Bank Jago".into(),
            wallet_index: 1,
            title: "Uang Masuk".into(),
            body: "Rp50.000 diterima di Kantong Nabung".into(),
            ..Default::default()
        };
        let parsed_jago = parse_bank_notification(&jago).unwrap();
        assert_eq!(parsed_jago.amount, 50_000);
        assert!(parsed_jago.is_incoming);

        let gopay = RawNotificationEvent {
            id: "3".into(),
            app_name: "GoPay".into(),
            wallet_index: 2,
            title: "Pembayaran QRIS".into(),
            body: "Pembayaran Rp 25.500 di Kopi Kenangan berhasil".into(),
            ..Default::default()
        };
        let parsed_gopay = parse_bank_notification(&gopay).unwrap();
        assert_eq!(parsed_gopay.amount, 25_500);
        assert!(!parsed_gopay.is_incoming);
        assert_eq!(parsed_gopay.wallet, WalletKind::EWallet);

        let shopee = RawNotificationEvent {
            id: "4".into(),
            app_name: "ShopeePay".into(),
            wallet_index: 2,
            title: "Isi Saldo".into(),
            body: "Top up berhasil Rp150.000,- ke ShopeePay".into(),
            ..Default::default()
        };
        assert_eq!(parse_bank_notification(&shopee).unwrap().amount, 150_000);

        let dana = RawNotificationEvent {
            id: "5".into(),
            app_name: "DANA".into(),
            wallet_index: 2,
            title: "Saldo Masuk".into(),
            body: "IDR 75,000.00 diterima dari teman".into(),
            ..Default::default()
        };
        assert_eq!(parse_bank_notification(&dana).unwrap().amount, 75_000);

        // OTP & promo notifications must ALWAYS be ignored even if containing Rupiah!
        let otp = RawNotificationEvent {
            id: "6".into(),
            app_name: "myBCA".into(),
            wallet_index: 1,
            title: "Kode Keamanan".into(),
            body: "Transaksi Rp 500.000. Kode OTP 839201 jangan berikan ke siapa pun.".into(),
            ..Default::default()
        };
        assert_eq!(parse_bank_notification(&otp), None);

        let promo = RawNotificationEvent {
            id: "7".into(),
            app_name: "GoPay".into(),
            wallet_index: 2,
            title: "Promo Spesial".into(),
            body: "Dapatkan cashback s.d Rp 50.000 hari ini!".into(),
            ..Default::default()
        };
        assert_eq!(parse_bank_notification(&promo), None);
    }

    #[test]
    fn parses_inter_app_transfer_and_disambiguates_dana_word() {
        let topup = RawNotificationEvent {
            id: "t1".into(),
            pkg: "com.bca.mybca.omni.android".into(),
            app_name: "myBCA".into(),
            wallet_index: 1,
            title: "Top Up Berhasil".into(),
            body: "Top up DANA Rp 600.000 ke 081234567890 berhasil".into(),
            ts_secs: 1_750_000_000,
            ..Default::default()
        };
        let parsed = parse_bank_notification(&topup).unwrap();
        assert!(parsed.is_transfer);
        assert_eq!(parsed.app_name, "myBCA");
        assert_eq!(parsed.target_app, "DANA");
        assert_eq!(parsed.route_label(), "myBCA → DANA");
        assert_eq!(parsed.amount, 600_000);
        assert!(!parsed.summary.contains("081234567890"));
        assert!(parsed.summary.contains("••••"));

        let incoming_via = RawNotificationEvent {
            id: "t2".into(),
            pkg: "id.dana".into(),
            app_name: "DANA".into(),
            wallet_index: 2,
            title: "Isi Saldo Berhasil".into(),
            body: "Berhasil isi saldo Rp 600.000 via myBCA".into(),
            ts_secs: 1_750_000_001,
            ..Default::default()
        };
        let parsed_via = parse_bank_notification(&incoming_via).unwrap();
        assert!(parsed_via.is_transfer);
        assert_eq!(parsed_via.route_label(), "myBCA → DANA");
        assert_eq!(parsed_via.amount, 600_000);

        // Lowercase "dana masuk" means incoming funds, NOT the DANA e-wallet.
        let mandiri = RawNotificationEvent {
            id: "t3".into(),
            pkg: "id.bmri.livin".into(),
            app_name: "Livin' by Mandiri".into(),
            wallet_index: 1,
            title: "Dana Masuk".into(),
            body: "Dana masuk Rp 250.000 telah diterima di rekening Anda".into(),
            ..Default::default()
        };
        let parsed_mandiri = parse_bank_notification(&mandiri).unwrap();
        assert!(!parsed_mandiri.is_transfer);
        assert!(parsed_mandiri.is_incoming);
        assert_eq!(parsed_mandiri.target_app, "");
    }

    #[test]
    fn rejects_non_transaction_promos_shipping_paylater_and_unpaid_reminders() {
        let cases = [
            (
                "com.shopee.id",
                "Shopee",
                "Paket Dikirim",
                "Pesananmu sedang dikirim kurir COD Rp 125.000",
            ),
            (
                "com.shopee.id",
                "Shopee",
                "Gratis Ongkir",
                "Gratis Ongkir Rp0 & Cashback s/d Rp 50.000",
            ),
            (
                "com.gojek.app",
                "Gojek",
                "GoPayLater",
                "Aktivasi PayLater limit hingga Rp 20.000.000",
            ),
            (
                "id.dana",
                "DANA",
                "Menunggu Pembayaran",
                "Menunggu pembayaran Virtual Account Rp 320.000 sebelum jatuh tempo",
            ),
            (
                "com.bca.mybca.omni.android",
                "myBCA",
                "Transfer Gagal",
                "Transfer Rp 100.000 gagal diproses",
            ),
        ];
        for (idx, (pkg, app_name, title, body)) in cases.into_iter().enumerate() {
            let ev = RawNotificationEvent {
                id: format!("noise-{idx}"),
                pkg: pkg.into(),
                app_name: app_name.into(),
                wallet_index: 2,
                title: title.into(),
                body: body.into(),
                ..Default::default()
            };
            assert_eq!(
                parse_bank_notification(&ev),
                None,
                "expected reject for: {title} / {body}"
            );
        }
    }
}
