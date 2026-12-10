pub mod model;
pub mod security;

use chrono::{Datelike, Local, TimeZone, Timelike};
use model::{
    AutoDetectSnapshotDto, EntryKind, Goal, ImportOutcome, InstalledBankAppDto, MAX_APP_WALLETS,
    ParsedBankTx, RecurrenceFreq, RecurringPlan, SavingsData, Store, WalletKind, WalletLedgerEntry,
    WalletRole, add_goal, add_recurring_plan, add_wallet_account, best_saving_streak,
    challenge_saved_so_far, challenge_spec, challenge_step_amount, choice_from_deadline,
    compute_analytics, compute_badges, daily_mission_progress, date_time_label, delete_entry,
    delete_goal, delete_recurring_plan, due_recurring_plans, execute_recurring_plan,
    format_compact_rupiah, format_masked, format_rupiah, format_signed_rupiah, goal_pace_text,
    icon_to_index, index_to_icon, level_progress_percent, load_demo_data, mascot_next_text,
    mascot_speech_quote, mascot_stage_name, now_seconds, parse_bank_notification,
    parse_rupiah_input, projected_monthly_saving, record_deposit, record_transfer,
    record_wallet_entry, record_withdrawal, reset_all_data, resolve_distinct_index, saving_streak,
    savings_level, set_or_reset_challenge, simulate_goal_plan, skip_recurring_plan,
    stamp_challenge, time_of_day_greeting, today_deposited, toggle_archive_goal, toggle_lock_goal,
    toggle_pin_goal, toggle_recurring_plan, update_goal, wallet_account_balance, wallet_breakdown,
    weekly_breakdown,
};
use security::zeroize_string;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc, time::Instant};

slint::include_modules!();

#[derive(Debug, Clone)]
enum PendingConfirm {
    None,
    DeleteGoal(u64),
    DeleteEntry(u64),
    DeletePlan(u64),
    RestoreBackup(String),
    ResetData,
    LoadDemo,
}

#[derive(Default)]
struct PlatformOps {
    show_kbd: Option<Box<dyn Fn()>>,
    hide_kbd: Option<Box<dyn Fn()>>,
    export_doc: Option<Rc<dyn Fn(&str, &str, &str)>>,
    pick_import_doc: Option<Box<dyn Fn()>>,
    share_text: Option<Box<dyn Fn(&str, &str)>>,
    copy_clipboard: Option<Box<dyn Fn(&str)>>,
    request_clipboard: Option<Box<dyn Fn()>>,
    fetch_autodetect_json: Option<Rc<dyn Fn() -> Option<String>>>,
    refresh_autodetect: Option<Rc<dyn Fn()>>,
    open_notif_settings: Option<Box<dyn Fn()>>,
    open_app_info: Option<Box<dyn Fn()>>,
    set_autodetect_master: Option<Box<dyn Fn(bool)>>,
    toggle_bank_app: Option<Box<dyn Fn(&str)>>,
    set_all_bank_apps: Option<Box<dyn Fn(bool)>>,
    dismiss_detected_tx: Option<Rc<dyn Fn(&str)>>,
    clear_all_detected_txs: Option<Box<dyn Fn()>>,
    request_post_notif: Option<Box<dyn Fn()>>,
    ack_open_detected_tx: Option<Rc<dyn Fn(&str)>>,
    simulate_detected_tx: Option<Box<dyn Fn()>>,
    pick_wallet_image: Option<Rc<dyn Fn(&str)>>,
    pick_receipt_photo: Option<Rc<dyn Fn(bool)>>,
    search_giphy: Option<Rc<dyn Fn(&str, &str)>>,
    get_giphy_key: Option<Rc<dyn Fn() -> Option<String>>>,
    save_giphy_key: Option<Rc<dyn Fn(&str)>>,
}

struct AppRuntime {
    store: Store,
    export_dir: PathBuf,
    wallet_card_images: HashMap<u64, slint::Image>,
    poke_count: u32,
    poke_combo: u8,
    last_poke_at: Option<Instant>,
    toast_seq: u64,
    mascot_seq: u64,
    hop_seq: u64,
    pending_confirm: PendingConfirm,
    pending_import_json: Option<String>,
    selected_week_day: usize,
    goal_filter: i32,
    history_filter: i32,
    history_period: i32,
    history_search: String,
    wallet_stats_period: i32,
    wallet_stats_wallet_filter: i32,
    deadline_modified: bool,
    pin_buffer: String,
    portal_timer: slint::Timer,
    burst_timer: slint::Timer,
    celeb_timer: slint::Timer,
    touch_idle_timer: slint::Timer,
    last_touch_bump: Option<Instant>,
    autodetect_permission: bool,
    autodetect_master: bool,
    autodetect_post_notif: bool,
    installed_bank_apps: Vec<InstalledBankAppDto>,
    detected_txs: Vec<ParsedBankTx>,
    reviewing_detected_tx_id: Option<String>,
    pending_open_detected_tx_id: Option<String>,
    ack_open_detected_tx: Option<Rc<dyn Fn(&str)>>,
}

fn ordered_active_goals(data: &SavingsData) -> Vec<&Goal> {
    let mut list: Vec<&Goal> = data.goals.iter().filter(|g| !g.archived).collect();
    list.sort_by_key(|goal| (!goal.pinned, goal.created_at));
    list
}

fn ordered_archived_goals(data: &SavingsData) -> Vec<&Goal> {
    let mut list: Vec<&Goal> = data.goals.iter().filter(|g| g.archived).collect();
    list.sort_by_key(|goal| std::cmp::Reverse(goal.created_at));
    list
}

fn show_toast(ui: &MainWindow, runtime: &Rc<RefCell<AppRuntime>>, message: &str, kind: i32) {
    let seq = {
        let mut rt = runtime.borrow_mut();
        rt.toast_seq = rt.toast_seq.saturating_add(1);
        rt.toast_seq
    };
    ui.set_toast_message(message.into());
    ui.set_toast_kind(kind);
    ui.set_toast_visible(true);

    let weak = ui.as_weak();
    let rt_weak = Rc::clone(runtime);
    slint::Timer::single_shot(std::time::Duration::from_millis(2_800), move || {
        if rt_weak.borrow().toast_seq == seq
            && let Some(ui) = weak.upgrade()
        {
            ui.set_toast_visible(false);
        }
    });
}

fn trigger_mascot_mood(
    ui: &MainWindow,
    runtime: &Rc<RefCell<AppRuntime>>,
    mood: i32,
    duration_ms: u64,
) {
    if !ui.global::<Theme>().get_animations_enabled() && mood != 2 {
        return;
    }
    let seq = {
        let mut rt = runtime.borrow_mut();
        rt.mascot_seq = rt.mascot_seq.saturating_add(1);
        rt.mascot_seq
    };
    ui.set_mascot_mood(mood);

    let weak = ui.as_weak();
    let rt_weak = Rc::clone(runtime);
    slint::Timer::single_shot(std::time::Duration::from_millis(duration_ms), move || {
        if rt_weak.borrow().mascot_seq == seq
            && let Some(ui) = weak.upgrade()
        {
            ui.set_mascot_mood(0);
        }
    });
}

fn trigger_mascot_hop(ui: &MainWindow, runtime: &Rc<RefCell<AppRuntime>>) {
    if !ui.global::<Theme>().get_animations_enabled() {
        return;
    }
    let seq = {
        let mut rt = runtime.borrow_mut();
        rt.hop_seq = rt.hop_seq.saturating_add(1);
        rt.hop_seq
    };
    ui.set_mascot_poke_hop(true);

    let weak = ui.as_weak();
    let rt_weak = Rc::clone(runtime);
    slint::Timer::single_shot(std::time::Duration::from_millis(240), move || {
        if rt_weak.borrow().hop_seq == seq
            && let Some(ui) = weak.upgrade()
        {
            ui.set_mascot_poke_hop(false);
        }
    });
}

fn trigger_mascot_burst(ui: &MainWindow, runtime: &Rc<RefCell<AppRuntime>>, label: &str) {
    if !ui.global::<Theme>().get_animations_enabled() {
        return;
    }
    ui.set_mascot_burst_label(label.into());
    ui.set_mascot_burst_t(0.02);

    let weak = ui.as_weak();
    let rt_weak = Rc::clone(runtime);
    let step = Rc::new(RefCell::new(0_u32));
    runtime.borrow().burst_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(16),
        move || {
            let Some(ui) = weak.upgrade() else {
                rt_weak.borrow().burst_timer.stop();
                return;
            };
            let mut cur = step.borrow_mut();
            *cur += 1;
            const TOTAL: u32 = 30;
            if *cur >= TOTAL {
                ui.set_mascot_burst_t(0.0);
                rt_weak.borrow().burst_timer.stop();
            } else {
                let t = *cur as f32 / TOTAL as f32;
                let eased = 1.0 - (1.0 - t).powi(2);
                ui.set_mascot_burst_t(eased);
            }
        },
    );
}

fn trigger_celebration(ui: &MainWindow, runtime: &Rc<RefCell<AppRuntime>>) {
    if !ui.global::<Theme>().get_animations_enabled() {
        return;
    }
    ui.set_celebration_progress(0.0);
    ui.set_celebration_active(true);

    let weak = ui.as_weak();
    let rt_weak = Rc::clone(runtime);
    let step = Rc::new(RefCell::new(0_u32));
    runtime.borrow().celeb_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(16),
        move || {
            let Some(ui) = weak.upgrade() else {
                rt_weak.borrow().celeb_timer.stop();
                return;
            };
            let mut cur = step.borrow_mut();
            *cur += 1;
            const TOTAL: u32 = 52;
            if *cur >= TOTAL {
                ui.set_celebration_active(false);
                ui.set_celebration_progress(0.0);
                rt_weak.borrow().celeb_timer.stop();
            } else {
                ui.set_celebration_progress(*cur as f32 / TOTAL as f32);
            }
        },
    );
}

fn theme_portal_colors(palette_index: u8, dark_mode: bool) -> (slint::Color, slint::Color) {
    if dark_mode {
        match palette_index {
            1 => (
                slint::Color::from_rgb_u8(0x16, 0x1c, 0x17),
                slint::Color::from_rgb_u8(0x9c, 0xc9, 0x7f),
            ),
            2 => (
                slint::Color::from_rgb_u8(0x1d, 0x16, 0x1b),
                slint::Color::from_rgb_u8(0xf2, 0x9a, 0xb4),
            ),
            3 => (
                slint::Color::from_rgb_u8(0x15, 0x19, 0x22),
                slint::Color::from_rgb_u8(0x7e, 0xbc, 0xf5),
            ),
            _ => (
                slint::Color::from_rgb_u8(0x19, 0x16, 0x19),
                slint::Color::from_rgb_u8(0xff, 0xcf, 0x6e),
            ),
        }
    } else {
        match palette_index {
            1 => (
                slint::Color::from_rgb_u8(0xf3, 0xf7, 0xee),
                slint::Color::from_rgb_u8(0xa8, 0xd4, 0x89),
            ),
            2 => (
                slint::Color::from_rgb_u8(0xff, 0xf3, 0xf6),
                slint::Color::from_rgb_u8(0xff, 0xb4, 0xca),
            ),
            3 => (
                slint::Color::from_rgb_u8(0xf1, 0xf7, 0xfe),
                slint::Color::from_rgb_u8(0x8f, 0xc8, 0xff),
            ),
            _ => (
                slint::Color::from_rgb_u8(0xff, 0xf6, 0xea),
                slint::Color::from_rgb_u8(0xff, 0xd7, 0x73),
            ),
        }
    }
}

fn trigger_theme_portal(
    ui: &MainWindow,
    runtime: &Rc<RefCell<AppRuntime>>,
    target_dark: bool,
    target_palette: u8,
    toast_msg: &'static str,
    toast_kind: i32,
) {
    let persisted = {
        let mut state = runtime.borrow_mut();
        let prev_dark = state.store.data.dark_mode;
        let prev_palette = state.store.data.theme_index;
        state.store.data.dark_mode = target_dark;
        state.store.data.theme_index = target_palette;
        if state.store.save().is_err() {
            state.store.data.dark_mode = prev_dark;
            state.store.data.theme_index = prev_palette;
            false
        } else {
            true
        }
    };
    if !persisted {
        show_toast(ui, runtime, "Pengaturan tampilan belum tersimpan.", 2);
        return;
    }

    if !ui.global::<Theme>().get_animations_enabled() {
        refresh_ui(ui, &runtime.borrow());
        show_toast(ui, runtime, toast_msg, toast_kind);
        return;
    }

    let (bg, ring) = theme_portal_colors(target_palette, target_dark);
    ui.set_portal_bg(bg);
    ui.set_portal_ring(ring);
    ui.set_portal_to_dark(target_dark);
    ui.set_portal_expand(0.04);
    ui.set_portal_opacity(1.0);
    ui.set_portal_active(true);

    let weak = ui.as_weak();
    let rt_weak = Rc::clone(runtime);
    let step = Rc::new(RefCell::new(0_u32));
    let switched = Rc::new(RefCell::new(false));
    runtime.borrow().portal_timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(16),
        move || {
            let Some(ui) = weak.upgrade() else {
                rt_weak.borrow().portal_timer.stop();
                return;
            };
            let mut cur = step.borrow_mut();
            *cur += 1;
            const EXPAND_FRAMES: u32 = 16;
            const FADE_FRAMES: u32 = 10;
            const TOTAL_FRAMES: u32 = EXPAND_FRAMES + FADE_FRAMES;

            if *cur <= EXPAND_FRAMES {
                let t = *cur as f32 / EXPAND_FRAMES as f32;
                let eased = 1.0 - (1.0 - t).powi(3);
                ui.set_portal_expand(eased.max(0.04));
                if *cur == EXPAND_FRAMES && !*switched.borrow() {
                    *switched.borrow_mut() = true;
                    refresh_ui(&ui, &rt_weak.borrow());
                    show_toast(&ui, &rt_weak, toast_msg, toast_kind);
                }
            } else if *cur < TOTAL_FRAMES {
                let fade_t = (*cur - EXPAND_FRAMES) as f32 / FADE_FRAMES as f32;
                ui.set_portal_expand(1.0);
                ui.set_portal_opacity((1.0 - fade_t).clamp(0.0, 1.0));
            } else {
                ui.set_portal_active(false);
                ui.set_portal_expand(0.0);
                ui.set_portal_opacity(1.0);
                rt_weak.borrow().portal_timer.stop();
            }
        },
    );
}

fn update_goal_simulation(ui: &MainWindow, data: &SavingsData) {
    let target = parse_rupiah_input(&ui.get_goal_target()).unwrap_or(0);
    let saved = if ui.get_goal_form_editing() {
        let gid = ui.get_editing_goal_id().max(0) as u64;
        data.goals
            .iter()
            .find(|g| g.id == gid)
            .map(|g| g.saved)
            .unwrap_or(0)
    } else {
        0
    };
    let sim = simulate_goal_plan(
        target,
        saved,
        ui.get_goal_deadline_choice(),
        data.daily_mission_target,
    );
    ui.set_goal_simulation_text(sim.into());
}

#[cfg(not(target_os = "android"))]
fn desktop_copy_clipboard(text: &str) -> bool {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let Ok(mut child) = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$input | Out-String -Stream | Set-Clipboard",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(text.as_bytes());
    }
    child.wait().is_ok_and(|s| s.success())
}

#[cfg(not(target_os = "android"))]
fn desktop_read_clipboard() -> Option<String> {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Get-Clipboard -Raw",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() { None } else { Some(text) }
}

fn handle_import_submit(ui: &MainWindow, runtime: &Rc<RefCell<AppRuntime>>) {
    let raw = ui.get_import_text().to_string();
    let mut pin_str = ui.get_import_pin().to_string();
    let trimmed_pin = pin_str.trim().to_owned();
    let pin_opt = if trimmed_pin.is_empty() {
        None
    } else {
        Some(trimmed_pin.as_str())
    };
    let result = {
        let mut state = runtime.borrow_mut();
        let export_dir = state.export_dir.clone();
        state.store.import_payload_str(&export_dir, &raw, pin_opt)
    };
    zeroize_string(&mut pin_str);

    match result {
        Ok(ImportOutcome::Imported { goals, entries }) => {
            ui.set_import_text("".into());
            ui.set_import_pin("".into());
            ui.set_import_needs_pin(false);
            ui.set_import_status_text("".into());
            ui.set_import_status_is_error(false);
            ui.set_show_import_export_dialog(false);
            ui.global::<Theme>().invoke_dismiss_soft_keyboard();
            sync_settings_drafts(ui, &runtime.borrow().store.data);
            refresh_ui(ui, &runtime.borrow());
            trigger_mascot_burst(ui, runtime, "✨ Impor Sukses!");
            trigger_celebration(ui, runtime);
            show_toast(
                ui,
                runtime,
                &format!("Berhasil mengimpor {goals} target & {entries} catatan! 🎉"),
                0,
            );
        }
        Ok(ImportOutcome::NeedsBackupPin) => {
            ui.set_import_needs_pin(true);
            ui.set_import_status_is_error(true);
            ui.set_import_status_text(
                "Cadangan ini terenkripsi PIN. Masukkan PIN HP asal lalu ketuk Pulihkan.".into(),
            );
        }
        Err(msg) => {
            ui.set_import_status_is_error(true);
            ui.set_import_status_text(msg.into());
        }
    }
}

fn sync_selected_goal_amounts(ui: &MainWindow, data: &SavingsData) {
    let goals = ordered_active_goals(data);
    let idx = (ui.get_selected_goal_index().max(0) as usize).min(goals.len().saturating_sub(1));
    if let Some(goal) = goals.get(idx) {
        let rem = goal.target.saturating_sub(goal.saved);
        ui.set_selected_goal_remaining_str(rem.to_string().into());
        ui.set_selected_goal_saved_str(goal.saved.to_string().into());
        ui.set_selected_is_locked(goal.locked);
    } else {
        ui.set_selected_goal_remaining_str("0".into());
        ui.set_selected_goal_saved_str("0".into());
        ui.set_selected_is_locked(false);
    }

    let from_idx =
        (ui.get_transfer_from_index().max(0) as usize).min(goals.len().saturating_sub(1));
    if let Some(from_goal) = goals.get(from_idx) {
        let saved = from_goal.saved;
        ui.set_transfer_from_locked(from_goal.locked);
        ui.set_transfer_25_str(
            ((saved / 4).max(if saved > 0 { 1 } else { 0 }))
                .to_string()
                .into(),
        );
        ui.set_transfer_50_str(
            ((saved / 2).max(if saved > 0 { 1 } else { 0 }))
                .to_string()
                .into(),
        );
        ui.set_transfer_all_str(saved.to_string().into());
    } else {
        ui.set_transfer_from_locked(false);
        ui.set_transfer_25_str("0".into());
        ui.set_transfer_50_str("0".into());
        ui.set_transfer_all_str("0".into());
    }
}

fn sync_settings_drafts(ui: &MainWindow, data: &SavingsData) {
    let profile_name = if data.profile_name.trim().is_empty() {
        "Agil".to_owned()
    } else {
        data.profile_name.clone()
    };
    ui.set_profile_draft(profile_name.into());
    ui.set_daily_mission_draft(data.daily_mission_target.to_string().into());
}

fn build_goal_item(goal: &Goal, entries: &[model::Entry], now_secs: u64, hide: bool) -> GoalItem {
    let progress = if goal.target == 0 {
        0
    } else {
        ((goal.saved.min(goal.target) as f64 / goal.target as f64) * 100.0).round() as i32
    };
    let is_complete = goal.saved >= goal.target;
    GoalItem {
        id: goal.id as i32,
        name: goal.name.clone().into(),
        icon_id: icon_to_index(&goal.icon),
        saved_text: format_masked(format_rupiah(goal.saved), hide).into(),
        target_text: format!("Target {}", format_masked(format_rupiah(goal.target), hide)).into(),
        remaining_text: if is_complete {
            "Impian tercapai! 🎉".into()
        } else {
            format!(
                "Sisa {}",
                format_masked(format_rupiah(goal.target - goal.saved), hide)
            )
            .into()
        },
        pace_text: goal_pace_text(goal, entries, now_secs, hide).into(),
        progress_text: format!("{progress}%").into(),
        progress,
        is_complete,
        can_withdraw: !goal.locked && !goal.archived && goal.saved > 0,
        pinned: goal.pinned,
        locked: goal.locked,
        archived: goal.archived,
        accent_index: goal.accent_index as i32,
        saved_raw_str: goal.saved.to_string().into(),
        remaining_raw_str: goal.target.saturating_sub(goal.saved).to_string().into(),
        deadline_days_choice: choice_from_deadline(goal.deadline_at, now_secs),
    }
}

fn build_plan_item(
    plan: &RecurringPlan,
    data: &SavingsData,
    now_secs: u64,
    hide: bool,
) -> RecurringPlanItem {
    let goal = data.goals.iter().find(|g| g.id == plan.goal_id);
    let goal_missing = goal.is_none();
    let goal_archived = goal.is_some_and(|g| g.archived);
    let goal_name = goal
        .map(|g| g.name.clone())
        .unwrap_or_else(|| "Target terhapus".into());
    let icon_id = goal.map(|g| icon_to_index(&g.icon)).unwrap_or(0);
    let is_due = plan.active && !goal_missing && !goal_archived && plan.next_due_at <= now_secs;
    let due_text = if goal_missing {
        "Target terhapus".into()
    } else if goal_archived {
        "Target diarsipkan".into()
    } else if is_due {
        format!("Jatuh tempo · {}", plan.wallet.label())
    } else {
        let diff_days = plan.next_due_at.saturating_sub(now_secs).div_ceil(86_400);
        if diff_days <= 1 {
            format!("Besok · {}", plan.wallet.label())
        } else {
            format!("{diff_days} hr lagi · {}", plan.wallet.label())
        }
    };
    RecurringPlanItem {
        id: plan.id as i32,
        name: plan.name.clone().into(),
        goal_name: goal_name.into(),
        icon_id,
        amount_text: format_masked(format_rupiah(plan.amount), hide).into(),
        freq_label: plan.freq.label().into(),
        due_text: due_text.into(),
        is_due,
        active: plan.active,
    }
}

fn build_activity_item(
    entry: &model::Entry,
    now_dt: chrono::DateTime<Local>,
    hide: bool,
) -> ActivityItem {
    let kind_int = match entry.kind {
        EntryKind::Deposit => 0,
        EntryKind::Expense => 1,
        EntryKind::Transfer => 2,
    };
    let title = match entry.kind {
        EntryKind::Deposit => {
            if entry.note.trim().is_empty() {
                entry.goal_name.clone()
            } else {
                format!("{} · {}", entry.goal_name, entry.note)
            }
        }
        EntryKind::Expense => {
            if entry.note.trim().is_empty() {
                format!("Pakai · {}", entry.goal_name)
            } else {
                entry.note.clone()
            }
        }
        EntryKind::Transfer => {
            format!("{} → {}", entry.goal_name, entry.target_goal_name)
        }
    };
    let time_str = date_time_label(entry.created_at, now_dt);
    let subtitle = match entry.kind {
        EntryKind::Deposit => format!("{time_str} · {}", entry.wallet.label()),
        EntryKind::Expense => format!(
            "{time_str} · {} · {}",
            entry.goal_name,
            entry.wallet.label()
        ),
        EntryKind::Transfer => {
            if entry.note.trim().is_empty() {
                time_str
            } else {
                format!("{time_str} · {}", entry.note)
            }
        }
    };
    let prefix = match entry.kind {
        EntryKind::Deposit => "+",
        EntryKind::Expense => "−",
        EntryKind::Transfer => "⇄ ",
    };
    let amount = if hide {
        format!("{prefix}Rp ••••")
    } else {
        format!("{prefix}{}", format_rupiah(entry.amount))
    };

    ActivityItem {
        id: entry.id as i32,
        title: title.into(),
        subtitle: subtitle.into(),
        amount: amount.into(),
        icon_id: icon_to_index(&entry.icon),
        kind: kind_int,
        is_expense: entry.kind == EntryKind::Expense,
        is_transfer: entry.kind == EntryKind::Transfer,
    }
}

fn build_wallet_activity_item(
    entry: &WalletLedgerEntry,
    wallet_name: &str,
    now_dt: chrono::DateTime<Local>,
    hide: bool,
) -> ActivityItem {
    let title = if entry.note.trim().is_empty() {
        if entry.is_income {
            "Saldo masuk".to_owned()
        } else {
            "Pengeluaran".to_owned()
        }
    } else {
        entry.note.clone()
    };
    let prefix = if entry.is_income { "+" } else { "−" };
    ActivityItem {
        id: entry.id as i32,
        title: title.into(),
        subtitle: format!(
            "{} · {wallet_name}",
            date_time_label(entry.created_at, now_dt)
        )
        .into(),
        amount: if hide {
            format!("{prefix}Rp ••••").into()
        } else {
            format!("{prefix}{}", format_rupiah(entry.amount)).into()
        },
        icon_id: 0,
        kind: if entry.is_income { 0 } else { 1 },
        is_expense: !entry.is_income,
        is_transfer: false,
    }
}

const WALLET_CATEGORY_LABELS: [&str; 8] = [
    "Makanan",
    "Transportasi",
    "Belanja",
    "Tagihan",
    "Kesehatan",
    "Hiburan",
    "Pendidikan",
    "Lainnya",
];

fn wallet_category_label(index: i32) -> &'static str {
    WALLET_CATEGORY_LABELS
        .get(index.clamp(0, 7) as usize)
        .copied()
        .unwrap_or("Lainnya")
}

fn wallet_category_index(category: &str) -> i32 {
    WALLET_CATEGORY_LABELS
        .iter()
        .position(|known| known.eq_ignore_ascii_case(category.trim()))
        .unwrap_or(7) as i32
}

fn prune_unselected_giphy_cache(rt: &AppRuntime) {
    let Some(files_dir) = rt.export_dir.parent() else {
        return;
    };
    let gif_dir = files_dir.join("giphy");
    let retained_paths = rt
        .store
        .data
        .wallet_accounts
        .iter()
        .filter_map(|wallet| {
            let path = PathBuf::from(&wallet.card_image_path);
            path.starts_with(&gif_dir).then_some(path)
        })
        .collect::<Vec<_>>();
    let Ok(entries) = std::fs::read_dir(&gif_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.starts_with(&gif_dir)
            && !retained_paths.iter().any(|retained| retained == &path)
            && entry.file_type().is_ok_and(|kind| kind.is_file())
        {
            let _ = std::fs::remove_file(path);
        }
    }
}

fn remove_orphan_card_art(rt: &AppRuntime, old_path: &str) {
    if old_path.is_empty() {
        return;
    }
    let Some(files_dir) = rt.export_dir.parent() else {
        return;
    };
    let path = PathBuf::from(old_path);
    if !path.starts_with(files_dir.join("card-art"))
        || rt
            .store
            .data
            .wallet_accounts
            .iter()
            .any(|wallet| wallet.card_image_path == old_path)
    {
        return;
    }
    let _ = std::fs::remove_file(path);
}

fn guess_wallet_category(text: &str) -> i32 {
    let lower = text.to_lowercase();
    if [
        "makan", "resto", "restoran", "kopi", "cafe", "café", "food", "warung",
    ]
    .iter()
    .any(|word| lower.contains(word))
    {
        0
    } else if [
        "ojek",
        "transport",
        "grab",
        "gojek",
        "parkir",
        "tol",
        "bensin",
    ]
    .iter()
    .any(|word| lower.contains(word))
    {
        1
    } else if ["belanja", "market", "mart", "supermarket", "shop", "store"]
        .iter()
        .any(|word| lower.contains(word))
    {
        2
    } else if [
        "listrik",
        "air",
        "internet",
        "tagihan",
        "pulsa",
        "pascabayar",
    ]
    .iter()
    .any(|word| lower.contains(word))
    {
        3
    } else if ["klinik", "dokter", "apotek", "farmasi", "rumah sakit"]
        .iter()
        .any(|word| lower.contains(word))
    {
        4
    } else if ["bioskop", "game", "hiburan", "streaming", "spotify"]
        .iter()
        .any(|word| lower.contains(word))
    {
        5
    } else if ["sekolah", "kampus", "buku", "kursus", "pendidikan"]
        .iter()
        .any(|word| lower.contains(word))
    {
        6
    } else {
        7
    }
}

#[cfg(target_os = "android")]
fn parse_receipt_amount(text: &str) -> Option<u64> {
    let mut best: Option<(u8, u64)> = None;
    for line in text.lines() {
        let lower = line.to_lowercase();
        let score = if [
            "grand total",
            "total bayar",
            "total",
            "jumlah bayar",
            "amount",
        ]
        .iter()
        .any(|word| lower.contains(word))
        {
            4
        } else if lower.contains("rp") || lower.contains("idr") {
            3
        } else if ["bayar", "tunai", "debit", "kredit"]
            .iter()
            .any(|word| lower.contains(word))
        {
            2
        } else {
            1
        };
        for token in line.split_whitespace() {
            let token =
                token.trim_matches(|ch: char| !ch.is_ascii_digit() && ch != '.' && ch != ',');
            if token.is_empty() || !token.chars().any(|ch| ch.is_ascii_digit()) {
                continue;
            }
            let digits = token
                .chars()
                .filter(char::is_ascii_digit)
                .collect::<String>();
            if digits.len() < 3 || digits.len() > 15 {
                continue;
            }
            let amount = if token.contains(['.', ',']) {
                let last_sep = token.rfind(['.', ',']).unwrap_or(0);
                let decimals = token[last_sep + 1..]
                    .chars()
                    .filter(char::is_ascii_digit)
                    .count();
                if decimals == 2 && token[..last_sep].contains(['.', ',']) {
                    token[..last_sep]
                        .chars()
                        .filter(char::is_ascii_digit)
                        .collect::<String>()
                        .parse::<u64>()
                        .ok()
                } else if decimals == 2 {
                    digits
                        .get(..digits.len().saturating_sub(2))
                        .and_then(|whole| whole.parse::<u64>().ok())
                } else {
                    digits.parse::<u64>().ok()
                }
            } else {
                digits.parse::<u64>().ok()
            };
            let Some(amount) = amount.filter(|amount| (100..=1_000_000_000_000).contains(amount))
            else {
                continue;
            };
            if best.is_none_or(|(old_score, old_amount)| {
                score > old_score || (score == old_score && amount > old_amount)
            }) {
                best = Some((score, amount));
            }
        }
    }
    best.map(|(_, amount)| amount)
}

#[cfg(target_os = "android")]
fn receipt_merchant(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| {
            let lower = line.to_lowercase();
            line.chars().any(char::is_alphabetic)
                && ![
                    "total",
                    "rp",
                    "idr",
                    "tunai",
                    "kembali",
                    "terima kasih",
                    "thank",
                ]
                .iter()
                .any(|word| lower.contains(word))
                && line.chars().count() <= 42
        })
        .unwrap_or("Pengeluaran dari struk")
        .chars()
        .take(42)
        .collect()
}

fn build_wallet_category_stats(
    data: &SavingsData,
    wallet_filter: i32,
    period: i32,
    now_dt: chrono::DateTime<Local>,
    hide: bool,
) -> (Vec<CategoryStatItem>, u64, u64) {
    let selected_wallet_id = if wallet_filter >= 0 {
        data.wallet_accounts
            .get(wallet_filter as usize)
            .filter(|wallet| wallet.role == WalletRole::General)
            .map(|wallet| wallet.id)
    } else {
        None
    };
    let week_start = now_dt.date_naive()
        - chrono::Duration::days(now_dt.weekday().num_days_from_monday() as i64);
    let mut week_total = 0_u64;
    let mut month_total = 0_u64;
    let mut selected_total = 0_u64;
    let mut categories = [0_u64; 8];

    for entry in data.wallet_entries.iter().filter(|entry| !entry.is_income) {
        if let Some(wallet_id) = selected_wallet_id
            && entry.wallet_id != wallet_id
        {
            continue;
        }
        let Some(entry_dt) = Local.timestamp_opt(entry.created_at as i64, 0).single() else {
            continue;
        };
        let in_week =
            entry_dt.date_naive() >= week_start && entry_dt.date_naive() <= now_dt.date_naive();
        let in_month = entry_dt.year() == now_dt.year() && entry_dt.month() == now_dt.month();
        if in_week {
            week_total = week_total.saturating_add(entry.amount);
        }
        if in_month {
            month_total = month_total.saturating_add(entry.amount);
        }
        if if period == 0 { in_week } else { in_month } {
            selected_total = selected_total.saturating_add(entry.amount);
            let index = wallet_category_index(&entry.category) as usize;
            categories[index] = categories[index].saturating_add(entry.amount);
        }
    }

    let mut sorted_categories = categories
        .iter()
        .enumerate()
        .filter(|(_, amount)| **amount > 0)
        .map(|(index, amount)| (index, *amount))
        .collect::<Vec<_>>();
    sorted_categories.sort_by(|(_, amount_a), (_, amount_b)| amount_b.cmp(amount_a));

    let mut covered_amount = 0_u64;
    let items = sorted_categories
        .into_iter()
        .map(|(index, amount)| {
            let start = if selected_total == 0 {
                0.0
            } else {
                covered_amount as f64 / selected_total as f64
            };
            covered_amount = covered_amount.saturating_add(amount);
            let end = if selected_total == 0 {
                1.0
            } else {
                (covered_amount as f64 / selected_total as f64).min(1.0)
            };
            CategoryStatItem {
                label: WALLET_CATEGORY_LABELS[index].into(),
                amount_text: format_masked(format_rupiah(amount), hide).into(),
                percent: if selected_total == 0 {
                    0
                } else {
                    ((amount as f64 / selected_total as f64) * 100.0).round() as i32
                },
                category_index: index as i32,
                chart_path: wallet_category_chart_path(start, end).into(),
            }
        })
        .collect::<Vec<_>>();
    (items, week_total, month_total)
}

fn wallet_category_chart_path(start_ratio: f64, end_ratio: f64) -> String {
    let start_ratio = start_ratio.clamp(0.0, 1.0);
    let end_ratio = end_ratio.clamp(start_ratio, 1.0);
    let sweep_degrees = (end_ratio - start_ratio) * 360.0;
    if sweep_degrees >= 359.999 {
        return "M 50 2 A 48 48 0 1 1 50 98 A 48 48 0 1 1 50 2 Z M 50 18 A 32 32 0 1 0 50 82 A 32 32 0 1 0 50 18 Z".to_owned();
    }

    let point = |ratio: f64, radius: f64| {
        let angle = (ratio * 360.0 - 90.0).to_radians();
        (50.0 + radius * angle.cos(), 50.0 + radius * angle.sin())
    };
    let (outer_start_x, outer_start_y) = point(start_ratio, 48.0);
    let (outer_end_x, outer_end_y) = point(end_ratio, 48.0);
    let (inner_end_x, inner_end_y) = point(end_ratio, 32.0);
    let (inner_start_x, inner_start_y) = point(start_ratio, 32.0);
    let large_arc = if sweep_degrees > 180.0 { 1 } else { 0 };

    format!(
        "M {outer_start_x:.3} {outer_start_y:.3} A 48 48 0 {large_arc} 1 {outer_end_x:.3} {outer_end_y:.3} L {inner_end_x:.3} {inner_end_y:.3} A 32 32 0 {large_arc} 0 {inner_start_x:.3} {inner_start_y:.3} Z"
    )
}

#[cfg(target_os = "android")]
fn scan_receipt_image(
    image_path: &std::path::Path,
) -> Result<(String, String, i32, String), String> {
    let files_dir = image_path
        .parent()
        .and_then(std::path::Path::parent)
        .ok_or_else(|| "Lokasi struk tidak bisa dibaca.".to_owned())?;
    let detection_path = files_dir.join("ocr/text-detection.rten");
    let recognition_path = files_dir.join("ocr/text-recognition.rten");
    let detection_model = rten::Model::load_file(detection_path).map_err(|_| {
        "Model OCR tidak bisa dibaca. Buka kembali aplikasi lalu coba lagi.".to_owned()
    })?;
    let recognition_model = rten::Model::load_file(recognition_path).map_err(|_| {
        "Model OCR tidak bisa dibaca. Buka kembali aplikasi lalu coba lagi.".to_owned()
    })?;
    let engine = ocrs::OcrEngine::new(ocrs::OcrEngineParams {
        detection_model: Some(detection_model),
        recognition_model: Some(recognition_model),
        ..Default::default()
    })
    .map_err(|_| "Mesin baca struk gagal disiapkan.".to_owned())?;
    let image = image::open(image_path).map_err(|_| {
        "Format foto ini belum didukung. Coba pilih JPG, PNG, atau WebP.".to_owned()
    })?;
    let image = image.thumbnail(1800, 1800).into_rgb8();
    let source = ocrs::ImageSource::from_bytes(image.as_raw(), image.dimensions())
        .map_err(|_| "Ukuran foto tidak bisa diproses.".to_owned())?;
    let input = engine
        .prepare_input(source)
        .map_err(|_| "Foto struk belum bisa dibaca. Coba foto yang lebih terang.".to_owned())?;
    let recognized = engine
        .get_text(&input)
        .map_err(|_| "Teks pada struk belum terbaca jelas.".to_owned())?;
    let text = recognized.chars().take(1200).collect::<String>();
    let amount = parse_receipt_amount(&text)
        .map(|amount| amount.to_string())
        .unwrap_or_default();
    let note = receipt_merchant(&text);
    let category = guess_wallet_category(&text);
    Ok((amount, note, category, text))
}

fn entry_matches_period(
    created_at: u64,
    period: i32,
    now_dt: chrono::DateTime<Local>,
    now_secs: u64,
) -> bool {
    match period {
        1 => created_at >= now_secs.saturating_sub(7 * 86_400),
        2 => Local
            .timestamp_opt(created_at as i64, 0)
            .single()
            .is_some_and(|dt| dt.year() == now_dt.year() && dt.month() == now_dt.month()),
        3 => created_at >= now_secs.saturating_sub(90 * 86_400),
        _ => true,
    }
}

fn refresh_ui(ui: &MainWindow, rt: &AppRuntime) {
    let data = &rt.store.data;
    let hide = data.hide_balances;
    let now_dt = Local::now();
    let now_secs = now_seconds();

    let tier = data.effective_performance_tier();
    let theme = ui.global::<Theme>();
    theme.set_dark_mode(data.dark_mode);
    theme.set_palette_index(data.theme_index as i32);
    theme.set_anim_tier(tier as i32);
    theme.set_animations_enabled(tier > 0);

    let profile_name = if data.profile_name.trim().is_empty() {
        "Agil".to_owned()
    } else {
        data.profile_name.clone()
    };
    ui.set_profile_name(profile_name.clone().into());
    ui.set_avatar_index(data.avatar_index as i32);
    ui.set_hide_balances(hide);
    ui.set_has_pin(rt.store.is_pin_enabled());
    ui.set_greeting_text(
        format!("{}, {}!", time_of_day_greeting(now_dt.hour()), profile_name).into(),
    );

    if rt.store.is_vault_locked() {
        ui.set_total_text("Rp ••••".into());
        ui.set_projected_monthly_text("Rp ••••".into());
        ui.set_challenge_done(false);
        ui.set_challenge_percent(0.0);
        ui.set_mascot_quote("Brankas terkunci aman · ChaCha20-Poly1305 🔐".into());
        ui.set_has_goals(false);
        ui.set_can_transfer(false);
        ui.set_has_activity(false);
        ui.set_has_filtered_goals(false);
        ui.set_has_filtered_activity(false);
        ui.set_has_due_plans(false);
        ui.set_due_plan_count(0);
        ui.set_has_plans(false);
        ui.set_has_archived_goals(false);
        ui.set_has_wallets(false);
        ui.set_has_backups(false);
        ui.set_featured_goals(ModelRc::new(VecModel::from(Vec::<GoalItem>::new())));
        ui.set_goals(ModelRc::new(VecModel::from(Vec::<GoalItem>::new())));
        ui.set_archived_goals(ModelRc::new(VecModel::from(Vec::<GoalItem>::new())));
        ui.set_goal_choices(ModelRc::new(VecModel::from(Vec::<GoalChoice>::new())));
        ui.set_goal_shares(ModelRc::new(VecModel::from(Vec::<GoalShareItem>::new())));
        ui.set_due_plans(ModelRc::new(
            VecModel::from(Vec::<RecurringPlanItem>::new()),
        ));
        ui.set_recurring_plans(ModelRc::new(
            VecModel::from(Vec::<RecurringPlanItem>::new()),
        ));
        ui.set_wallet_stats(ModelRc::new(VecModel::from(Vec::<WalletStatItem>::new())));
        ui.set_wallet_accounts(ModelRc::new(
            VecModel::from(Vec::<WalletAccountItem>::new()),
        ));
        ui.set_wallet_category_stats(ModelRc::new(VecModel::from(Vec::<CategoryStatItem>::new())));
        ui.set_can_add_wallet(false);
        ui.set_recent_activities(ModelRc::new(VecModel::from(Vec::<ActivityItem>::new())));
        ui.set_activities(ModelRc::new(VecModel::from(Vec::<ActivityItem>::new())));
        ui.set_backups(ModelRc::new(VecModel::from(Vec::<BackupItem>::new())));
        apply_autodetect_ui(ui, rt);
        return;
    }

    let analytics = compute_analytics(data, now_dt);
    let level = savings_level(analytics.total_saved);
    ui.set_total_text(format_masked(format_rupiah(analytics.total_saved), hide).into());
    ui.set_mascot_level(level as i32);
    ui.set_mascot_level_label(format!("Lv. {level} · {}", mascot_stage_name(level)).into());
    ui.set_mascot_next_text(mascot_next_text(level, analytics.total_saved, hide).into());
    ui.set_level_progress(level_progress_percent(analytics.total_saved));
    ui.set_mascot_quote(mascot_speech_quote(data, now_dt, rt.poke_count).into());

    let total_wallet_balance = data
        .wallet_accounts
        .iter()
        .map(|wallet| wallet_account_balance(data, wallet.id))
        .fold(0_i128, i128::saturating_add);
    ui.set_wallets_total_text(
        format_masked(format_signed_rupiah(total_wallet_balance), hide).into(),
    );

    let wallet_account_items: Vec<WalletAccountItem> = data
        .wallet_accounts
        .iter()
        .enumerate()
        .map(|(index, wallet)| {
            let amount = wallet_account_balance(data, wallet.id);
            let monthly_expense = data
                .wallet_entries
                .iter()
                .filter(|entry| entry.wallet_id == wallet.id && !entry.is_income)
                .filter(|entry| {
                    Local
                        .timestamp_opt(entry.created_at as i64, 0)
                        .single()
                        .is_some_and(|date| {
                            date.year() == now_dt.year() && date.month() == now_dt.month()
                        })
                })
                .fold(0_u64, |total, entry| total.saturating_add(entry.amount));
            WalletAccountItem {
                wallet_index: index.min(i32::MAX as usize) as i32,
                name: wallet.name.clone().into(),
                amount_text: format_masked(format_signed_rupiah(amount), hide).into(),
                is_savings: wallet.role == WalletRole::Savings,
                card_template: wallet.card_template as i32,
                has_card_image: rt.wallet_card_images.contains_key(&wallet.id),
                card_image: rt
                    .wallet_card_images
                    .get(&wallet.id)
                    .cloned()
                    .unwrap_or_default(),
                expense_text: if wallet.role == WalletRole::Savings {
                    "".into()
                } else {
                    format!(
                        "Keluar bulan ini · {}",
                        format_masked(format_compact_rupiah(monthly_expense), hide)
                    )
                    .into()
                },
                target_text: if wallet.role == WalletRole::Savings {
                    format_masked(format_rupiah(analytics.total_target), hide).into()
                } else {
                    "".into()
                },
                progress_percent: if wallet.role == WalletRole::Savings {
                    analytics.overall_progress
                } else {
                    0
                },
            }
        })
        .collect();
    ui.set_can_add_wallet(data.wallet_accounts.len() < MAX_APP_WALLETS);
    ui.set_wallet_accounts(ModelRc::new(VecModel::from(wallet_account_items)));
    ui.set_wallet_stats_period(rt.wallet_stats_period);
    ui.set_wallet_stats_wallet_filter(rt.wallet_stats_wallet_filter);
    let (category_stats, week_spend, month_spend) = build_wallet_category_stats(
        data,
        rt.wallet_stats_wallet_filter,
        rt.wallet_stats_period,
        now_dt,
        hide,
    );
    ui.set_wallet_category_stats(ModelRc::new(VecModel::from(category_stats)));
    ui.set_wallet_spend_week_text(format_masked(format_rupiah(week_spend), hide).into());
    ui.set_wallet_spend_month_text(format_masked(format_rupiah(month_spend), hide).into());

    ui.set_monthly_net_text(
        format_masked(format_signed_rupiah(analytics.monthly_net), hide).into(),
    );
    ui.set_monthly_inflow_text(format_masked(format_rupiah(analytics.monthly_inflow), hide).into());
    ui.set_monthly_outflow_text(
        format_masked(format_rupiah(analytics.monthly_outflow), hide).into(),
    );
    ui.set_average_deposit_text(
        format_masked(format_rupiah(analytics.average_deposit), hide).into(),
    );
    ui.set_largest_deposit_text(
        format_masked(format_rupiah(analytics.largest_deposit), hide).into(),
    );
    ui.set_lifetime_saved_text(format_masked(format_rupiah(analytics.lifetime_saved), hide).into());
    let projected = projected_monthly_saving(&data.entries, now_secs);
    ui.set_projected_monthly_text(if projected == 0 {
        "Belum ada laju 30 hari".into()
    } else {
        format_masked(format!("{} / 30 hari", format_rupiah(projected)), hide).into()
    });
    ui.set_retention_text(format!("{}%", analytics.retention_percent).into());
    ui.set_archived_goal_count(analytics.archived_goals as i32);

    let active_goals = ordered_active_goals(data);
    let archived = ordered_archived_goals(data);
    let goal_count = active_goals.len();
    ui.set_goal_count_label(format!("{goal_count} target").into());
    ui.set_goal_status_sub(if goal_count == 0 {
        if analytics.archived_goals > 0 {
            format!("{} target tersimpan di arsip", analytics.archived_goals).into()
        } else {
            "Mulai impian pertamamu".into()
        }
    } else if analytics.completed_goals == goal_count {
        "Semua impian aktif tercapai!".into()
    } else {
        format!(
            "{} berjalan · {} selesai",
            analytics.active_goals, analytics.completed_goals
        )
        .into()
    });
    ui.set_goal_overview_text(
        format!(
            "{} / {}",
            format_masked(format_compact_rupiah(analytics.total_saved), hide),
            format_masked(format_compact_rupiah(analytics.total_target), hide)
        )
        .into(),
    );
    ui.set_overall_progress(analytics.overall_progress);

    let streak = saving_streak(&data.entries, now_dt);
    let best_streak = best_saving_streak(&data.entries);
    ui.set_streak_text(if streak == 0 {
        "Mulai yuk".into()
    } else {
        format!("{streak} hari").into()
    });
    ui.set_streak_active(streak > 0);
    ui.set_best_streak_text(format!("{best_streak} hari").into());
    ui.set_deposit_count_text(format!("{} transaksi", data.entries.len()).into());

    let today_saved = today_deposited(&data.entries, now_dt);
    ui.set_today_saved_text(format_masked(format_rupiah(today_saved), hide).into());
    ui.set_daily_mission_target_text(
        format_masked(format_rupiah(data.daily_mission_target), hide).into(),
    );
    ui.set_daily_mission_progress(daily_mission_progress(
        today_saved,
        data.daily_mission_target,
    ));
    ui.set_daily_mission_done(today_saved >= data.daily_mission_target);
    ui.set_daily_mission_remaining_raw(
        data.daily_mission_target
            .saturating_sub(today_saved)
            .min(i32::MAX as u64) as i32,
    );

    // Weekly rhythm & selected day
    let week_stats = weekly_breakdown(&data.entries, now_dt);
    let saved_days_count = week_stats.iter().filter(|d| d.has_saved).count();
    ui.set_week_saved_text(format!("{saved_days_count} hari nabung").into());
    let selected_day = rt.selected_week_day.min(week_stats.len().saturating_sub(1));
    ui.set_selected_week_day(selected_day as i32);
    if let Some(day) = week_stats.get(selected_day) {
        let detail = if day.saved_amount > 0 {
            format!(
                "{}: +{}",
                day.label,
                format_masked(format_compact_rupiah(day.saved_amount), hide)
            )
        } else if day.is_future {
            format!("{}: Belum tiba", day.label)
        } else {
            format!("{}: Belum nabung", day.label)
        };
        ui.set_selected_day_detail(detail.into());
    }
    let week_items: Vec<SavingDay> = week_stats
        .iter()
        .map(|d| SavingDay {
            label: d.label.into(),
            saved: d.has_saved,
            is_today: d.is_today,
            is_future: d.is_future,
            amount_text: format_masked(format_compact_rupiah(d.saved_amount), hide).into(),
            bar_percent: d.bar_percent,
        })
        .collect();
    ui.set_week_days(ModelRc::new(VecModel::from(week_items)));

    // Ordered goals & filters
    let featured_items: Vec<GoalItem> = active_goals
        .iter()
        .take(3)
        .map(|g| build_goal_item(g, &data.entries, now_secs, hide))
        .collect();

    let filtered_goals: Vec<GoalItem> = active_goals
        .iter()
        .filter(|g| match rt.goal_filter {
            1 => g.saved < g.target,
            2 => g.saved >= g.target,
            _ => true,
        })
        .map(|g| build_goal_item(g, &data.entries, now_secs, hide))
        .collect();

    let archived_items: Vec<GoalItem> = archived
        .iter()
        .map(|g| build_goal_item(g, &data.entries, now_secs, hide))
        .collect();

    let choices: Vec<GoalChoice> = active_goals
        .iter()
        .map(|g| GoalChoice {
            id: g.id as i32,
            name: g.name.clone().into(),
            icon_id: icon_to_index(&g.icon),
            balance_text: format_masked(format_compact_rupiah(g.saved), hide).into(),
            remaining_str: g.target.saturating_sub(g.saved).to_string().into(),
            saved_str: g.saved.to_string().into(),
            locked: g.locked,
        })
        .collect();

    let shares: Vec<GoalShareItem> = active_goals
        .iter()
        .map(|g| {
            let pct = if analytics.total_saved == 0 {
                0
            } else {
                ((g.saved as f64 / analytics.total_saved as f64) * 100.0).round() as i32
            };
            GoalShareItem {
                name: g.name.clone().into(),
                icon_id: icon_to_index(&g.icon),
                percent: pct,
                amount_text: format_masked(format_compact_rupiah(g.saved), hide).into(),
                accent_index: g.accent_index as i32,
            }
        })
        .collect();

    // Wallet breakdown
    let wallets = wallet_breakdown(data);
    let has_wallets = wallets.iter().any(|w| w.net_amount > 0);
    let wallet_items: Vec<WalletStatItem> = wallets
        .into_iter()
        .map(|w| WalletStatItem {
            label: w.wallet.label().into(),
            amount_text: format_masked(format_compact_rupiah(w.net_amount), hide).into(),
            percent: w.percent,
            wallet_index: w.wallet.to_index(),
        })
        .collect();

    // Recurring plans
    let due_list = due_recurring_plans(data, now_secs);
    let due_items: Vec<RecurringPlanItem> = due_list
        .iter()
        .map(|p| build_plan_item(p, data, now_secs, hide))
        .collect();
    let all_plans: Vec<RecurringPlanItem> = data
        .recurring_plans
        .iter()
        .map(|p| build_plan_item(p, data, now_secs, hide))
        .collect();

    // Activities & filters
    let mut all_activities: Vec<(u64, ActivityItem)> = data
        .entries
        .iter()
        .map(|e| (e.created_at, build_activity_item(e, now_dt, hide)))
        .collect();
    all_activities.extend(data.wallet_entries.iter().map(|entry| {
        let wallet_name = data
            .wallet_accounts
            .iter()
            .find(|wallet| wallet.id == entry.wallet_id)
            .map(|wallet| wallet.name.as_str())
            .unwrap_or("Dompet");
        (
            entry.created_at,
            build_wallet_activity_item(entry, wallet_name, now_dt, hide),
        )
    }));
    all_activities.sort_by_key(|(created_at, _)| std::cmp::Reverse(*created_at));
    let recent_activities: Vec<ActivityItem> = all_activities
        .iter()
        .take(4)
        .map(|(_, item)| item.clone())
        .collect();

    let search_lower = rt.history_search.trim().to_lowercase();
    let mut filtered_activities: Vec<(u64, ActivityItem)> = data
        .entries
        .iter()
        .filter(|e| entry_matches_period(e.created_at, rt.history_period, now_dt, now_secs))
        .filter(|e| match rt.history_filter {
            1 => e.kind == EntryKind::Deposit,
            2 => e.kind == EntryKind::Expense,
            3 => e.kind == EntryKind::Transfer,
            _ => true,
        })
        .filter(|e| {
            if search_lower.is_empty() {
                true
            } else {
                e.goal_name.to_lowercase().contains(&search_lower)
                    || e.target_goal_name.to_lowercase().contains(&search_lower)
                    || e.note.to_lowercase().contains(&search_lower)
                    || e.wallet.label().to_lowercase().contains(&search_lower)
            }
        })
        .map(|e| (e.created_at, build_activity_item(e, now_dt, hide)))
        .collect();
    filtered_activities.extend(
        data.wallet_entries
            .iter()
            .filter(|entry| {
                entry_matches_period(entry.created_at, rt.history_period, now_dt, now_secs)
            })
            .filter(|entry| match rt.history_filter {
                1 => entry.is_income,
                2 => !entry.is_income,
                3 => false,
                _ => true,
            })
            .filter(|entry| {
                if search_lower.is_empty() {
                    true
                } else {
                    let wallet_name = data
                        .wallet_accounts
                        .iter()
                        .find(|wallet| wallet.id == entry.wallet_id)
                        .map(|wallet| wallet.name.to_lowercase())
                        .unwrap_or_default();
                    wallet_name.contains(&search_lower)
                        || entry.note.to_lowercase().contains(&search_lower)
                }
            })
            .map(|entry| {
                let wallet_name = data
                    .wallet_accounts
                    .iter()
                    .find(|wallet| wallet.id == entry.wallet_id)
                    .map(|wallet| wallet.name.as_str())
                    .unwrap_or("Dompet");
                (
                    entry.created_at,
                    build_wallet_activity_item(entry, wallet_name, now_dt, hide),
                )
            }),
    );
    filtered_activities.sort_by_key(|(created_at, _)| std::cmp::Reverse(*created_at));
    let filtered_activities: Vec<ActivityItem> = filtered_activities
        .into_iter()
        .map(|(_, item)| item)
        .collect();

    // Badges
    let badge_calcs = compute_badges(data, now_dt);
    let unlocked_count = badge_calcs.iter().filter(|b| b.unlocked).count();
    ui.set_badges_summary_text(
        format!("{unlocked_count} / {} lencana terbuka", badge_calcs.len()).into(),
    );
    let badge_items: Vec<BadgeItem> = badge_calcs
        .into_iter()
        .map(|b| BadgeItem {
            title: b.title.into(),
            desc: b.desc.into(),
            progress_text: b.progress_text.into(),
            unlocked: b.unlocked,
            icon_kind: b.icon_kind,
            progress: b.progress,
        })
        .collect();

    // Backups list
    let backup_files = Store::list_backups(&rt.export_dir);
    let backup_items: Vec<BackupItem> = backup_files
        .into_iter()
        .take(6)
        .map(|b| {
            let kb = b.size_bytes.div_ceil(1024);
            let date = date_time_label(b.modified_secs, now_dt);
            BackupItem {
                filename: b.filename.clone().into(),
                label: format!("{} · {kb} KB · {date}", b.filename).into(),
            }
        })
        .collect();

    ui.set_has_goals(!active_goals.is_empty());
    ui.set_can_transfer(active_goals.len() >= 2 && active_goals.iter().any(|g| g.saved > 0));
    ui.set_has_activity(!data.entries.is_empty() || !data.wallet_entries.is_empty());
    ui.set_has_filtered_goals(!filtered_goals.is_empty());
    ui.set_has_filtered_activity(!filtered_activities.is_empty());
    ui.set_has_due_plans(!due_items.is_empty());
    ui.set_due_plan_count(due_items.len() as i32);
    ui.set_has_plans(!all_plans.is_empty());
    ui.set_has_archived_goals(!archived_items.is_empty());
    ui.set_has_wallets(has_wallets);
    ui.set_has_backups(!backup_items.is_empty());

    ui.set_featured_goals(ModelRc::new(VecModel::from(featured_items)));
    ui.set_goals(ModelRc::new(VecModel::from(filtered_goals)));
    ui.set_archived_goals(ModelRc::new(VecModel::from(archived_items)));
    ui.set_goal_choices(ModelRc::new(VecModel::from(choices)));
    ui.set_goal_shares(ModelRc::new(VecModel::from(shares)));
    ui.set_due_plans(ModelRc::new(VecModel::from(due_items)));
    ui.set_recurring_plans(ModelRc::new(VecModel::from(all_plans)));
    ui.set_wallet_stats(ModelRc::new(VecModel::from(wallet_items)));
    ui.set_recent_activities(ModelRc::new(VecModel::from(recent_activities)));
    ui.set_activities(ModelRc::new(VecModel::from(filtered_activities)));
    ui.set_badges(ModelRc::new(VecModel::from(badge_items)));
    ui.set_backups(ModelRc::new(VecModel::from(backup_items)));

    // Tantangan Celengan Seru
    let ch = &data.challenge;
    let (ch_title, ch_steps, ch_target) = challenge_spec(ch.mode);
    let ch_saved = challenge_saved_so_far(ch.mode, ch.completed_steps);
    let ch_done = ch.completed_steps >= ch_steps;
    let ch_next = if ch_done {
        0
    } else {
        challenge_step_amount(ch.mode, ch.completed_steps)
    };
    ui.set_challenge_mode((ch.mode % 3) as i32);
    ui.set_challenge_title(format!("{ch_title} · Target {}", format_rupiah(ch_target)).into());
    ui.set_challenge_progress_text(
        format!(
            "{}/{} langkah · Terkumpul {}",
            ch.completed_steps.min(ch_steps),
            ch_steps,
            format_masked(format_rupiah(ch_saved), hide)
        )
        .into(),
    );
    ui.set_challenge_percent((ch.completed_steps as f32 / ch_steps.max(1) as f32).clamp(0.0, 1.0));
    ui.set_challenge_done(ch_done);
    ui.set_challenge_next_label(if ch_done {
        "Tantangan Selesai! 🎉".into()
    } else {
        format!(
            "Cap Langkah #{} · +{}",
            ch.completed_steps + 1,
            format_rupiah(ch_next)
        )
        .into()
    });

    sync_selected_goal_amounts(ui, data);
    apply_autodetect_ui(ui, rt);
}

fn apply_autodetect_ui(ui: &MainWindow, rt: &AppRuntime) {
    ui.set_autodetect_permission_granted(rt.autodetect_permission);
    ui.set_autodetect_master_enabled(rt.autodetect_master);
    ui.set_autodetect_post_notif_granted(rt.autodetect_post_notif);

    let checked_count = rt.installed_bank_apps.iter().filter(|a| a.checked).count() as i32;
    let app_items: Vec<BankAppItem> = rt
        .installed_bank_apps
        .iter()
        .map(|app| BankAppItem {
            pkg: app.pkg.clone().into(),
            name: app.name.clone().into(),
            kind_label: match app.wallet_index {
                2 => "E-Wallet".into(),
                3 => "Investasi".into(),
                _ => "Bank".into(),
            },
            is_wallet: app.wallet_index == 2,
            checked: app.checked,
        })
        .collect();
    ui.set_checked_bank_apps_count(checked_count);
    ui.set_installed_bank_apps(ModelRc::new(VecModel::from(app_items)));

    if rt.store.is_vault_locked() {
        ui.set_has_detected_txs(false);
        ui.set_detected_tx_count(0);
        ui.set_detected_txs(ModelRc::new(VecModel::from(Vec::<DetectedTxItem>::new())));
        return;
    }

    let now_dt = Local::now();
    let hide = rt.store.data.hide_balances;
    let tx_items: Vec<DetectedTxItem> = rt
        .detected_txs
        .iter()
        .take(5)
        .map(|tx| {
            let prefix = if tx.is_transfer {
                "⇄ "
            } else if tx.is_incoming {
                "+"
            } else {
                "−"
            };
            let raw_amount = format!("{prefix}{}", format_rupiah(tx.amount));
            DetectedTxItem {
                id: tx.id.clone().into(),
                app_name: tx.app_name.clone().into(),
                route_label: tx.route_label().into(),
                wallet_label: tx.wallet.label().into(),
                wallet_index: tx.wallet.to_index(),
                amount_raw: tx.amount.to_string().into(),
                amount_text: format_masked(raw_amount, hide).into(),
                summary: tx.summary.clone().into(),
                time_label: date_time_label(tx.ts_secs, now_dt).into(),
                is_incoming: tx.is_incoming,
                is_transfer: tx.is_transfer,
            }
        })
        .collect();

    let count = rt.detected_txs.len() as i32;
    ui.set_has_detected_txs(count > 0);
    ui.set_detected_tx_count(count);
    ui.set_detected_txs(ModelRc::new(VecModel::from(tx_items)));
}

fn prefill_detected_deposit_or_withdraw(
    ui: &MainWindow,
    data: &SavingsData,
    tx: &ParsedBankTx,
    as_deposit: bool,
) {
    let active = ordered_active_goals(data);
    let goal_idx = if as_deposit {
        0
    } else {
        active
            .iter()
            .position(|g| !g.locked && g.saved >= tx.amount)
            .or_else(|| active.iter().position(|g| !g.locked && g.saved > 0))
            .unwrap_or(0)
    };
    ui.set_selected_goal_index(goal_idx as i32);
    ui.set_selected_wallet_index(tx.wallet.to_index());
    sync_selected_goal_amounts(ui, data);
    ui.set_deposit_amount(tx.amount.to_string().into());
    ui.set_amount_preview(format_rupiah(tx.amount).into());
    let note_src = if tx.is_transfer {
        format!("Pindah Saldo · {}", tx.route_label())
    } else {
        format!("{} · {}", tx.app_name, tx.summary)
    };
    let note: String = note_src.chars().take(48).collect();
    ui.set_deposit_note(note.into());
    ui.set_form_error("".into());
    ui.set_show_autodetect_dialog(false);
    ui.set_show_quick_sheet(false);
    if as_deposit {
        ui.set_show_save_dialog(true);
    } else {
        ui.set_show_withdraw_dialog(true);
    }
}

fn open_detected_expense_dialog(
    ui: &MainWindow,
    runtime: &Rc<RefCell<AppRuntime>>,
    tx: &ParsedBankTx,
) {
    let wallet_index = {
        let mut state = runtime.borrow_mut();
        state.reviewing_detected_tx_id = Some(tx.id.clone());
        state
            .store
            .data
            .wallet_accounts
            .iter()
            .position(|wallet| wallet.role == WalletRole::General)
            .unwrap_or(0)
    };
    let note: String = format!("{} · {}", tx.app_name, tx.summary)
        .chars()
        .take(78)
        .collect();
    ui.set_active_tab(0);
    ui.set_show_autodetect_dialog(false);
    ui.set_show_quick_sheet(false);
    ui.set_selected_wallet_account_index(wallet_index as i32);
    ui.set_wallet_entry_is_income(false);
    ui.set_wallet_entry_is_detected(true);
    ui.set_wallet_entry_amount(tx.amount.to_string().into());
    ui.set_wallet_entry_note(note.into());
    ui.set_wallet_entry_category_index(guess_wallet_category(&tx.summary));
    ui.set_wallet_entry_error("".into());
    ui.set_show_wallet_entry_dialog(true);
}

fn open_detected_tx_modal(ui: &MainWindow, runtime: &Rc<RefCell<AppRuntime>>, tx_id: &str) {
    if ui.get_is_locked() {
        runtime.borrow_mut().pending_open_detected_tx_id = Some(tx_id.to_owned());
        show_toast(
            ui,
            runtime,
            "Buka kunci PIN untuk mencatat transaksi terdeteksi 🔔",
            2,
        );
        return;
    }

    let (tx_opt, has_goals, transfer_indices) = {
        let mut state = runtime.borrow_mut();
        let active = ordered_active_goals(&state.store.data);
        let has_goals = !active.is_empty();
        let found = state.detected_txs.iter().find(|t| t.id == tx_id).cloned();
        let xfer_idx = if let Some(ref tx) = found
            && tx.is_transfer
            && active.len() >= 2
        {
            active
                .iter()
                .position(|g| !g.locked && g.saved >= tx.amount)
                .or_else(|| active.iter().position(|g| !g.locked && g.saved > 0))
                .map(|from_idx| {
                    let to_idx = if from_idx == 0 { 1 } else { 0 };
                    (from_idx, to_idx)
                })
        } else {
            None
        };
        if found.is_some() {
            state.reviewing_detected_tx_id = Some(tx_id.to_owned());
        }
        (found, has_goals, xfer_idx)
    };

    let Some(tx) = tx_opt else {
        return;
    };

    if !tx.is_transfer && !tx.is_incoming {
        open_detected_expense_dialog(ui, runtime, &tx);
        return;
    }

    if !has_goals {
        ui.set_show_autodetect_dialog(false);
        ui.set_show_quick_sheet(false);
        ui.set_active_tab(0);
        ui.invoke_open_create_goal_dialog();
        show_toast(
            ui,
            runtime,
            "Buat target tabungan dulu sebelum mencatat transaksi ✨",
            2,
        );
        return;
    }

    ui.set_active_tab(0);
    if tx.is_transfer {
        if let Some((from_idx, to_idx)) = transfer_indices {
            ui.set_show_autodetect_dialog(false);
            ui.set_show_quick_sheet(false);
            ui.set_transfer_from_index(from_idx as i32);
            ui.set_transfer_to_index(to_idx as i32);
            sync_selected_goal_amounts(ui, &runtime.borrow().store.data);
            ui.set_deposit_amount(tx.amount.to_string().into());
            ui.set_amount_preview(format_rupiah(tx.amount).into());
            let note: String = format!("Pindah Saldo · {}", tx.route_label())
                .chars()
                .take(48)
                .collect();
            ui.set_deposit_note(note.into());
            ui.set_form_error("".into());
            ui.set_show_transfer_dialog(true);
        } else {
            let state = runtime.borrow();
            prefill_detected_deposit_or_withdraw(ui, &state.store.data, &tx, true);
        }
    } else {
        let state = runtime.borrow();
        prefill_detected_deposit_or_withdraw(ui, &state.store.data, &tx, tx.is_incoming);
    }
}

fn ingest_autodetect_snapshot_json(
    ui: &MainWindow,
    runtime: &Rc<RefCell<AppRuntime>>,
    snapshot_json: &str,
) {
    let Ok(dto) = serde_json::from_str::<AutoDetectSnapshotDto>(snapshot_json) else {
        return;
    };
    let parsed: Vec<ParsedBankTx> = dto
        .pending_raw
        .iter()
        .filter_map(parse_bank_notification)
        .collect();
    let open_id = dto.open_tx_id.trim().to_owned();
    let ack_cb = {
        let mut state = runtime.borrow_mut();
        state.autodetect_permission = dto.permission_granted;
        state.autodetect_master = dto.master_enabled;
        state.autodetect_post_notif = dto.post_notif_granted;
        state.installed_bank_apps = dto.installed_apps;
        state.detected_txs = parsed;
        if open_id.is_empty() {
            None
        } else {
            state.ack_open_detected_tx.clone()
        }
    };
    apply_autodetect_ui(ui, &runtime.borrow());
    if !open_id.is_empty() {
        if let Some(ref ack) = ack_cb {
            ack(&open_id);
        }
        open_detected_tx_modal(ui, runtime, &open_id);
    }
}

fn sync_autodetect_from_platform(
    ui: &MainWindow,
    runtime: &Rc<RefCell<AppRuntime>>,
    fetcher: &Option<Rc<dyn Fn() -> Option<String>>>,
) {
    if let Some(get_json) = fetcher
        && let Some(json) = get_json()
    {
        ingest_autodetect_snapshot_json(ui, runtime, &json);
    }
}

#[cfg(not(target_os = "android"))]
fn storage_path() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Saku")
        .join("savings.json")
}

#[cfg(not(target_os = "android"))]
fn backup_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Documents")
        .join("Saku Backups")
}

fn find_active_goal_index_by_id(data: &SavingsData, goal_id: i32) -> usize {
    if goal_id <= 0 {
        return 0;
    }
    ordered_active_goals(data)
        .iter()
        .position(|g| g.id == goal_id as u64)
        .unwrap_or(0)
}

fn active_goal_id_at_index(data: &SavingsData, index: i32) -> Option<u64> {
    let ordered = ordered_active_goals(data);
    ordered
        .get(index.max(0) as usize)
        .or_else(|| ordered.first())
        .map(|g| g.id)
}

fn show_deposit_outcome_toast(
    ui: &MainWindow,
    runtime: &Rc<RefCell<AppRuntime>>,
    outcome: &model::DepositOutcome,
    amount: u64,
) {
    trigger_mascot_hop(ui, runtime);
    trigger_mascot_burst(ui, runtime, &format!("+{}", format_compact_rupiah(amount)));
    if outcome.level_up || outcome.goal_just_completed {
        trigger_celebration(ui, runtime);
    }
    if outcome.level_up {
        if ui.global::<Theme>().get_animations_enabled() {
            ui.set_mascot_levelup(true);
            let w = ui.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(1_400), move || {
                if let Some(ui) = w.upgrade() {
                    ui.set_mascot_levelup(false);
                }
            });
        }
        trigger_mascot_mood(ui, runtime, 1, 2_200);
        show_toast(
            ui,
            runtime,
            &format!(
                "Level Up! Saku jadi Lv. {} · {}! 🌻",
                outcome.new_level,
                mascot_stage_name(outcome.new_level)
            ),
            1,
        );
    } else if outcome.goal_just_completed {
        trigger_mascot_mood(ui, runtime, 1, 2_200);
        show_toast(
            ui,
            runtime,
            &format!("Yeay! Target \"{}\" tercapai 100%! 🎉", outcome.goal_name),
            1,
        );
    } else {
        trigger_mascot_mood(ui, runtime, 2, 1_600);
        show_toast(
            ui,
            runtime,
            &format!(
                "+{} tersimpan ke {} 🌱",
                format_rupiah(amount),
                outcome.goal_name
            ),
            0,
        );
    }
}

fn lock_ui_session(ui: &MainWindow, runtime: &Rc<RefCell<AppRuntime>>) {
    let Ok(mut state) = runtime.try_borrow_mut() else {
        return;
    };
    if !state.store.is_pin_enabled() {
        return;
    }
    state.store.lock_vault();
    zeroize_string(&mut state.pin_buffer);
    ui.set_pin_input_len(0);
    ui.set_pin_lock_error("".into());
    ui.set_pin_current("".into());
    ui.set_pin_new("".into());
    ui.set_pin_confirm("".into());
    ui.set_deposit_amount("".into());
    ui.set_deposit_note("".into());
    ui.set_amount_preview("".into());
    ui.set_form_error("".into());
    ui.set_show_pin_setup_dialog(false);
    ui.set_show_save_dialog(false);
    ui.set_show_withdraw_dialog(false);
    ui.set_show_transfer_dialog(false);
    ui.set_show_goal_dialog(false);
    ui.set_show_plan_dialog(false);
    ui.set_show_confirm_dialog(false);
    ui.set_show_import_export_dialog(false);
    ui.set_show_autodetect_dialog(false);
    ui.set_show_wallet_create_dialog(false);
    ui.set_show_wallet_entry_dialog(false);
    ui.set_wallet_name_text("".into());
    ui.set_wallet_entry_amount("".into());
    ui.set_wallet_entry_note("".into());
    ui.set_wallet_entry_error("".into());
    ui.set_wallet_entry_is_detected(false);
    ui.set_show_quick_sheet(false);
    ui.set_is_locked(true);
    ui.global::<Theme>().invoke_dismiss_soft_keyboard();
    sync_settings_drafts(ui, &state.store.data);
    refresh_ui(ui, &state);
}

/// Pauses Beranda continuous ambient/mascot idle ticks while the user touches or flings
/// so Android renders touch-scroll frames immediately instead of waiting for finger release.
fn bump_touch_interaction(ui: &MainWindow, runtime: &Rc<RefCell<AppRuntime>>) {
    let now = Instant::now();
    let Ok(mut state) = runtime.try_borrow_mut() else {
        return;
    };
    if !ui.get_touch_interacting() {
        ui.set_touch_interacting(true);
    }
    let should_restart = state
        .last_touch_bump
        .is_none_or(|prev| now.duration_since(prev).as_millis() >= 80);
    if !should_restart {
        return;
    }
    state.last_touch_bump = Some(now);
    let weak = ui.as_weak();
    let rt_weak = Rc::clone(runtime);
    state.touch_idle_timer.start(
        slint::TimerMode::SingleShot,
        std::time::Duration::from_millis(420),
        move || {
            if let Ok(mut st) = rt_weak.try_borrow_mut() {
                st.last_touch_bump = None;
            }
            if let Some(ui) = weak.upgrade() {
                ui.set_touch_interacting(false);
            }
        },
    );
}

#[cfg(target_os = "android")]
type BgHookSlot = Rc<RefCell<Option<Box<dyn Fn()>>>>;

#[cfg(not(target_os = "android"))]
type BgHookSlot = Rc<RefCell<Option<Box<dyn Fn()>>>>;

#[cfg(target_os = "android")]
static ANDROID_UI: std::sync::Mutex<Option<slint::Weak<MainWindow>>> = std::sync::Mutex::new(None);

fn run_app(
    path: PathBuf,
    export_dir: PathBuf,
    on_background: Option<BgHookSlot>,
    on_touch_input: Option<BgHookSlot>,
    platform: PlatformOps,
) -> Result<(), Box<dyn std::error::Error>> {
    let (store, recovered_from_corrupt) = Store::load(path);
    let wallet_card_images = store
        .data
        .wallet_accounts
        .iter()
        .filter_map(|wallet| {
            if wallet.card_image_path.is_empty() {
                return None;
            }
            slint::Image::load_from_path(&PathBuf::from(&wallet.card_image_path))
                .ok()
                .map(|image| (wallet.id, image))
        })
        .collect::<HashMap<_, _>>();
    let initial_locked = store.is_vault_locked();
    let initial_lockout_err = if initial_locked {
        let now = now_seconds();
        if store.data.pin_lockout_until > now {
            let rem = store.data.pin_lockout_until - now;
            format!("Terlalu banyak percobaan salah. Tunggu {rem} detik.")
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    #[cfg(not(target_os = "android"))]
    let initial_bank_apps = vec![
        InstalledBankAppDto {
            pkg: "com.bca.mybca.omni.android".into(),
            name: "myBCA".into(),
            wallet_index: 1,
            checked: true,
        },
        InstalledBankAppDto {
            pkg: "com.jago.digitalBanking".into(),
            name: "Bank Jago".into(),
            wallet_index: 1,
            checked: true,
        },
        InstalledBankAppDto {
            pkg: "com.gojek.gopay".into(),
            name: "GoPay".into(),
            wallet_index: 2,
            checked: true,
        },
        InstalledBankAppDto {
            pkg: "com.shopeepay.id".into(),
            name: "ShopeePay".into(),
            wallet_index: 2,
            checked: true,
        },
        InstalledBankAppDto {
            pkg: "id.dana".into(),
            name: "DANA".into(),
            wallet_index: 2,
            checked: true,
        },
    ];
    #[cfg(target_os = "android")]
    let initial_bank_apps: Vec<InstalledBankAppDto> = Vec::new();

    #[cfg(not(target_os = "android"))]
    let initial_perm = true;
    #[cfg(target_os = "android")]
    let initial_perm = false;

    let today_idx = Local::now().weekday().num_days_from_monday() as usize;
    let runtime = Rc::new(RefCell::new(AppRuntime {
        store,
        export_dir: export_dir.clone(),
        wallet_card_images,
        poke_count: 0,
        poke_combo: 0,
        last_poke_at: None,
        toast_seq: 0,
        mascot_seq: 0,
        hop_seq: 0,
        pending_confirm: PendingConfirm::None,
        pending_import_json: None,
        selected_week_day: today_idx,
        goal_filter: 0,
        history_filter: 0,
        history_period: 0,
        history_search: String::new(),
        wallet_stats_period: 1,
        wallet_stats_wallet_filter: -1,
        deadline_modified: false,
        pin_buffer: String::new(),
        portal_timer: slint::Timer::default(),
        burst_timer: slint::Timer::default(),
        celeb_timer: slint::Timer::default(),
        touch_idle_timer: slint::Timer::default(),
        last_touch_bump: None,
        autodetect_permission: initial_perm,
        autodetect_master: true,
        autodetect_post_notif: true,
        installed_bank_apps: initial_bank_apps,
        detected_txs: Vec::new(),
        reviewing_detected_tx_id: None,
        pending_open_detected_tx_id: None,
        ack_open_detected_tx: platform.ack_open_detected_tx.clone(),
    }));

    let ui = MainWindow::new()?;
    #[cfg(target_os = "android")]
    if let Ok(mut guard) = ANDROID_UI.lock() {
        *guard = Some(ui.as_weak());
    }

    let gif_key = platform
        .get_giphy_key
        .as_ref()
        .and_then(|get| get())
        .unwrap_or_default();
    ui.set_gif_api_key(gif_key.into());

    sync_settings_drafts(&ui, &runtime.borrow().store.data);
    refresh_ui(&ui, &runtime.borrow());
    ui.set_is_locked(initial_locked);
    ui.set_pin_lock_error(initial_lockout_err.into());

    if let Some(ref fetcher) = platform.fetch_autodetect_json {
        if let Some(json) = fetcher() {
            ingest_autodetect_snapshot_json(&ui, &runtime, &json);
        }
    } else if let Some(ref refresh_ad) = platform.refresh_autodetect {
        refresh_ad();
    }

    if let Some(req_kbd) = platform.show_kbd {
        ui.global::<Theme>().on_request_soft_keyboard(move || {
            req_kbd();
        });
    }

    if let Some(hide_kbd) = platform.hide_kbd {
        ui.global::<Theme>().on_dismiss_soft_keyboard(move || {
            hide_kbd();
        });
    }

    if let Some(slot) = on_background {
        let weak_bg = ui.as_weak();
        let rt_bg = Rc::clone(&runtime);
        *slot.borrow_mut() = Some(Box::new(move || {
            if let Some(ui) = weak_bg.upgrade() {
                lock_ui_session(&ui, &rt_bg);
            }
        }));
    }

    if let Some(slot) = on_touch_input {
        let weak_touch = ui.as_weak();
        let rt_touch = Rc::clone(&runtime);
        *slot.borrow_mut() = Some(Box::new(move || {
            if let Some(ui) = weak_touch.upgrade() {
                bump_touch_interaction(&ui, &rt_touch);
            }
        }));
    }

    {
        let weak_scroll = ui.as_weak();
        let rt_scroll = Rc::clone(&runtime);
        ui.on_user_scrolled(move || {
            if let Some(ui) = weak_scroll.upgrade() {
                bump_touch_interaction(&ui, &rt_scroll);
            }
        });
    }

    if recovered_from_corrupt {
        show_toast(
            &ui,
            &runtime,
            "File utama sempat rusak, data otomatis dipulihkan dari cadangan.",
            2,
        );
    }

    // Poke Mascot
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_poke_mascot(move || {
            let Some(ui) = weak.upgrade() else { return };
            let (next_mood, burst_label) = {
                let mut state = rt.borrow_mut();
                state.poke_count = state.poke_count.saturating_add(1);
                let now = Instant::now();
                let in_combo = state
                    .last_poke_at
                    .is_some_and(|prev| now.duration_since(prev).as_millis() <= 1_800);
                state.poke_combo = if in_combo {
                    state.poke_combo.saturating_add(1)
                } else {
                    1
                };
                state.last_poke_at = Some(now);

                let quote = mascot_speech_quote(&state.store.data, Local::now(), state.poke_count);
                ui.set_mascot_quote(quote.into());
                if state.poke_combo >= 3 {
                    (4, "✨ Senang banget!")
                } else {
                    let mood = match state.poke_count % 3 {
                        1 => 2, // love
                        2 => 1, // excited
                        _ => 3, // cozy sleepy
                    };
                    let label = match state.poke_count % 4 {
                        1 => "♥",
                        2 => "✨ Semangat!",
                        3 => "♪ Nabung",
                        _ => "★ Yay!",
                    };
                    (mood, label)
                }
            };
            trigger_mascot_hop(&ui, &rt);
            trigger_mascot_mood(&ui, &rt, next_mood, 2_100);
            trigger_mascot_burst(&ui, &rt, burst_label);
        });
    }

    // Dark Mode (with circular portal bloom)
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_toggle_dark_mode(move || {
            let Some(ui) = weak.upgrade() else { return };
            let (target_dark, palette) = {
                let state = rt.borrow();
                (!state.store.data.dark_mode, state.store.data.theme_index)
            };
            let msg = if target_dark {
                "Mode gelap aktif 🌙"
            } else {
                "Mode terang aktif ☀️"
            };
            trigger_theme_portal(&ui, &rt, target_dark, palette, msg, 3);
        });
    }

    // Theme Palette (with circular portal bloom)
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_select_theme(move |idx| {
            let Some(ui) = weak.upgrade() else { return };
            let chosen = (idx.clamp(0, 3)) as u8;
            let (already, dark) = {
                let state = rt.borrow();
                (
                    state.store.data.theme_index == chosen,
                    state.store.data.dark_mode,
                )
            };
            if already {
                return;
            }
            let name = match chosen {
                1 => "Tema Matcha aktif 🍵",
                2 => "Tema Sakura aktif 🌸",
                3 => "Tema Langit aktif ☁️",
                _ => "Tema Mentari aktif 🌻",
            };
            trigger_theme_portal(&ui, &rt, dark, chosen, name, 0);
        });
    }

    // Privacy Mode
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_toggle_privacy(move || {
            let Some(ui) = weak.upgrade() else { return };
            let hidden = {
                let mut state = rt.borrow_mut();
                let prev = state.store.data.hide_balances;
                state.store.data.hide_balances = !prev;
                if state.store.save().is_err() {
                    state.store.data.hide_balances = prev;
                    return;
                }
                state.store.data.hide_balances
            };
            refresh_ui(&ui, &rt.borrow());
            show_toast(
                &ui,
                &rt,
                if hidden {
                    "Saldo disamarkan"
                } else {
                    "Saldo ditampilkan"
                },
                3,
            );
        });
    }

    // Performance & Animation Tier (0: Hemat, 1: Ringan, 2: Penuh)
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_set_anim_tier(move |tier_raw| {
            let Some(ui) = weak.upgrade() else { return };
            let tier = tier_raw.clamp(0, 2) as u8;
            {
                let mut state = rt.borrow_mut();
                let prev_tier = state.store.data.performance_tier;
                let prev_anim = state.store.data.animations_enabled;
                state.store.data.performance_tier = Some(tier);
                state.store.data.animations_enabled = tier > 0;
                if state.store.save().is_err() {
                    state.store.data.performance_tier = prev_tier;
                    state.store.data.animations_enabled = prev_anim;
                    show_toast(&ui, &rt, "Mode performa gagal disimpan.", 2);
                    return;
                }
            }
            refresh_ui(&ui, &rt.borrow());
            let label = match tier {
                0 => "Mode Hemat aktif (ramah perangkat low-end) 🔋",
                1 => "Mode Ringan aktif (halus & efisien) ⚡",
                _ => "Mode Penuh 60 FPS aktif ✨",
            };
            show_toast(&ui, &rt, label, 3);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_save_motion_preference(move |enabled| {
            let Some(ui) = weak.upgrade() else { return };
            let tier = if enabled { 2 } else { 0 };
            {
                let mut state = rt.borrow_mut();
                state.store.data.performance_tier = Some(tier);
                state.store.data.animations_enabled = enabled;
                let _ = state.store.save();
            }
            refresh_ui(&ui, &rt.borrow());
        });
    }

    // Save Profile Name
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_save_profile(move |name| {
            let Some(ui) = weak.upgrade() else { return };
            let clean = name.trim();
            if clean.is_empty() || clean.chars().count() > 24 {
                show_toast(&ui, &rt, "Nama panggilan perlu 1–24 karakter ya.", 2);
                return;
            }
            {
                let mut state = rt.borrow_mut();
                let prev = state.store.data.profile_name.clone();
                state.store.data.profile_name = clean.to_owned();
                if state.store.save().is_err() {
                    state.store.data.profile_name = prev;
                    show_toast(&ui, &rt, "Profil belum tersimpan.", 2);
                    return;
                }
            }
            refresh_ui(&ui, &rt.borrow());
            sync_settings_drafts(&ui, &rt.borrow().store.data);
            ui.global::<Theme>().invoke_dismiss_soft_keyboard();
            show_toast(&ui, &rt, "Nama profil berhasil disimpan ✨", 0);
        });
    }

    // Select Avatar
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_select_avatar(move |idx| {
            let Some(ui) = weak.upgrade() else { return };
            {
                let mut state = rt.borrow_mut();
                let prev = state.store.data.avatar_index;
                state.store.data.avatar_index = idx.clamp(0, 5) as u8;
                if state.store.save().is_err() {
                    state.store.data.avatar_index = prev;
                    return;
                }
            }
            refresh_ui(&ui, &rt.borrow());
        });
    }

    // Save Daily Mission Target
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_save_daily_mission(move |raw| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(target) = parse_rupiah_input(&raw).filter(|&v| v > 0) else {
                show_toast(&ui, &rt, "Isi nominal misi harian lebih dari Rp 0.", 2);
                return;
            };
            {
                let mut state = rt.borrow_mut();
                let prev = state.store.data.daily_mission_target;
                state.store.data.daily_mission_target = target;
                if state.store.save().is_err() {
                    state.store.data.daily_mission_target = prev;
                    show_toast(&ui, &rt, "Target misi gagal disimpan.", 2);
                    return;
                }
            }
            refresh_ui(&ui, &rt.borrow());
            sync_settings_drafts(&ui, &rt.borrow().store.data);
            ui.global::<Theme>().invoke_dismiss_soft_keyboard();
            show_toast(
                &ui,
                &rt,
                &format!("Misi harian diatur ke {}", format_rupiah(target)),
                0,
            );
        });
    }

    // Quick Action Sheet (+)
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_open_quick_action(move || {
            let Some(ui) = weak.upgrade() else { return };
            if ordered_active_goals(&rt.borrow().store.data).is_empty() {
                ui.invoke_open_create_goal_dialog();
            } else {
                ui.set_show_quick_sheet(true);
            }
        });
    }

    // Open Deposit Dialog
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_open_save_dialog(move |goal_id| {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().reviewing_detected_tx_id = None;
            let state = rt.borrow();
            if ordered_active_goals(&state.store.data).is_empty() {
                drop(state);
                ui.invoke_open_create_goal_dialog();
                return;
            }
            let idx = find_active_goal_index_by_id(&state.store.data, goal_id);
            ui.set_selected_goal_index(idx as i32);
            ui.set_selected_wallet_index(state.store.data.default_wallet.to_index());
            sync_selected_goal_amounts(&ui, &state.store.data);
            ui.set_deposit_amount("".into());
            ui.set_amount_preview("".into());
            ui.set_deposit_note("".into());
            ui.set_form_error("".into());
            ui.set_show_save_dialog(true);
        });
    }

    // Open Deposit Dialog prefilled for Daily Mission
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_open_mission_deposit(move || {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().reviewing_detected_tx_id = None;
            let state = rt.borrow();
            if ordered_active_goals(&state.store.data).is_empty() {
                drop(state);
                ui.invoke_open_create_goal_dialog();
                return;
            }
            let today_saved = today_deposited(&state.store.data.entries, Local::now());
            let rem = state
                .store
                .data
                .daily_mission_target
                .saturating_sub(today_saved);
            let prefill = if rem > 0 { rem } else { 5_000 };
            ui.set_selected_goal_index(0);
            ui.set_selected_wallet_index(state.store.data.default_wallet.to_index());
            sync_selected_goal_amounts(&ui, &state.store.data);
            ui.set_deposit_amount(prefill.to_string().into());
            ui.set_amount_preview(format_rupiah(prefill).into());
            ui.set_deposit_note("".into());
            ui.set_form_error("".into());
            ui.set_show_save_dialog(true);
        });
    }

    // Open Withdraw Dialog
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_open_withdraw_dialog(move |goal_id| {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().reviewing_detected_tx_id = None;
            let state = rt.borrow();
            let active = ordered_active_goals(&state.store.data);
            if active.is_empty() {
                drop(state);
                show_toast(
                    &ui,
                    &rt,
                    "Buat target aktif dulu sebelum catat pengeluaran.",
                    2,
                );
                return;
            }
            let idx = if goal_id > 0 {
                find_active_goal_index_by_id(&state.store.data, goal_id)
            } else {
                active
                    .iter()
                    .position(|g| g.saved > 0 && !g.locked)
                    .or_else(|| active.iter().position(|g| g.saved > 0))
                    .unwrap_or(0)
            };
            ui.set_selected_goal_index(idx as i32);
            ui.set_selected_wallet_index(state.store.data.default_wallet.to_index());
            sync_selected_goal_amounts(&ui, &state.store.data);
            ui.set_deposit_amount("".into());
            ui.set_deposit_note("".into());
            ui.set_amount_preview("".into());
            ui.set_form_error("".into());
            ui.set_show_withdraw_dialog(true);
        });
    }

    // Open Transfer Dialog
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_open_transfer_dialog(move || {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().reviewing_detected_tx_id = None;
            let state = rt.borrow();
            let ordered = ordered_active_goals(&state.store.data);
            if ordered.len() < 2 {
                drop(state);
                show_toast(
                    &ui,
                    &rt,
                    "Perlu minimal 2 target aktif untuk pindah saldo.",
                    2,
                );
                return;
            }
            let from_idx = ordered.iter().position(|g| g.saved > 0).unwrap_or(0);
            let to_idx = if from_idx == 0 { 1 } else { 0 };
            ui.set_transfer_from_index(from_idx as i32);
            ui.set_transfer_to_index(to_idx as i32);
            sync_selected_goal_amounts(&ui, &state.store.data);
            ui.set_deposit_amount("".into());
            ui.set_deposit_note("".into());
            ui.set_amount_preview("".into());
            ui.set_form_error("".into());
            ui.set_show_transfer_dialog(true);
        });
    }

    // Open Create Goal Dialog
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_open_create_goal_dialog(move || {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().deadline_modified = true;
            ui.set_goal_form_editing(false);
            ui.set_editing_goal_id(0);
            ui.set_goal_name("".into());
            ui.set_goal_target("".into());
            ui.set_goal_icon_id(0);
            ui.set_goal_accent_index(0);
            ui.set_goal_deadline_choice(0);
            ui.set_amount_preview("".into());
            ui.set_form_error("".into());
            update_goal_simulation(&ui, &rt.borrow().store.data);
            ui.set_show_goal_dialog(true);
        });
    }

    // Open wallet creation and movement dialogs.
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_open_wallet_create_dialog(move || {
            let Some(ui) = weak.upgrade() else { return };
            let state = rt.borrow();
            if state.store.data.wallet_accounts.len() >= MAX_APP_WALLETS {
                drop(state);
                show_toast(&ui, &rt, "Untuk sekarang maksimal 3 dompet dulu ya.", 2);
                return;
            }
            let next_label = state.store.data.wallet_accounts.len();
            drop(state);
            rt.borrow_mut().reviewing_detected_tx_id = None;
            ui.set_wallet_name_text(format!("Dompet {next_label}").into());
            ui.set_wallet_entry_error("".into());
            ui.set_show_wallet_create_dialog(true);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_open_wallet_card_customize(move |wallet_index| {
            let Some(ui) = weak.upgrade() else { return };
            let state = rt.borrow();
            let Some(wallet) = state
                .store
                .data
                .wallet_accounts
                .get(wallet_index.max(0) as usize)
            else {
                return;
            };
            ui.set_card_customize_wallet_index(wallet_index);
            ui.set_card_customize_template(wallet.card_template as i32);
            ui.set_card_customize_has_image(state.wallet_card_images.contains_key(&wallet.id));
            ui.set_wallet_gif_status("".into());
            ui.set_wallet_gif_results(ModelRc::new(VecModel::from(Vec::<GifSearchItem>::new())));
            ui.set_show_wallet_card_customize_dialog(true);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_select_wallet_card_template(move |template| {
            let Some(ui) = weak.upgrade() else { return };
            let wallet_index = ui.get_card_customize_wallet_index().max(0) as usize;
            let result = {
                let mut state = rt.borrow_mut();
                let Some(wallet_id) = state
                    .store
                    .data
                    .wallet_accounts
                    .get(wallet_index)
                    .map(|wallet| wallet.id)
                else {
                    return;
                };
                let snapshot = state.store.data.clone();
                let old_path = state
                    .store
                    .data
                    .wallet_accounts
                    .iter()
                    .find(|wallet| wallet.id == wallet_id)
                    .map(|wallet| wallet.card_image_path.clone())
                    .unwrap_or_default();
                if let Some(wallet) = state
                    .store
                    .data
                    .wallet_accounts
                    .iter_mut()
                    .find(|wallet| wallet.id == wallet_id)
                {
                    wallet.card_template = template.clamp(0, 5) as u8;
                    wallet.card_image_path.clear();
                }
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    Err("Template kartu belum tersimpan. Coba lagi ya.".to_owned())
                } else {
                    state.wallet_card_images.remove(&wallet_id);
                    remove_orphan_card_art(&state, &old_path);
                    Ok(())
                }
            };
            match result {
                Ok(()) => {
                    ui.set_card_customize_template(template.clamp(0, 5));
                    ui.set_card_customize_has_image(false);
                    refresh_ui(&ui, &rt.borrow());
                }
                Err(error) => show_toast(&ui, &rt, &error, 2),
            }
        });
    }

    {
        let pick_wallet_image = platform.pick_wallet_image.clone();
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_pick_wallet_card_image(move || {
            let Some(ui) = weak.upgrade() else { return };
            let wallet_id = rt
                .borrow()
                .store
                .data
                .wallet_accounts
                .get(ui.get_card_customize_wallet_index().max(0) as usize)
                .map(|wallet| wallet.id);
            let (Some(wallet_id), Some(pick)) = (wallet_id, pick_wallet_image.as_ref()) else {
                ui.set_wallet_gif_status("Pemilih gambar tersedia di aplikasi Android.".into());
                return;
            };
            pick(&wallet_id.to_string());
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_clear_wallet_card_image(move || {
            let Some(ui) = weak.upgrade() else { return };
            let wallet_index = ui.get_card_customize_wallet_index().max(0) as usize;
            let result = {
                let mut state = rt.borrow_mut();
                let Some(wallet_id) = state
                    .store
                    .data
                    .wallet_accounts
                    .get(wallet_index)
                    .map(|wallet| wallet.id)
                else {
                    return;
                };
                let snapshot = state.store.data.clone();
                let old_path = state
                    .store
                    .data
                    .wallet_accounts
                    .iter()
                    .find(|wallet| wallet.id == wallet_id)
                    .map(|wallet| wallet.card_image_path.clone())
                    .unwrap_or_default();
                if let Some(wallet) = state
                    .store
                    .data
                    .wallet_accounts
                    .iter_mut()
                    .find(|wallet| wallet.id == wallet_id)
                {
                    wallet.card_image_path.clear();
                }
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    Err("Gambar kartu belum bisa dihapus. Coba lagi ya.".to_owned())
                } else {
                    state.wallet_card_images.remove(&wallet_id);
                    remove_orphan_card_art(&state, &old_path);
                    Ok(())
                }
            };
            match result {
                Ok(()) => {
                    ui.set_card_customize_has_image(false);
                    refresh_ui(&ui, &rt.borrow());
                }
                Err(error) => show_toast(&ui, &rt, &error, 2),
            }
        });
    }

    {
        let search_giphy = platform.search_giphy.clone();
        let get_giphy_key = platform.get_giphy_key.clone();
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_search_wallet_gif(move |query| {
            let Some(ui) = weak.upgrade() else { return };
            let query = query.trim().chars().take(48).collect::<String>();
            if query.is_empty() {
                ui.set_wallet_gif_status("Tulis kata kunci GIF dulu ya.".into());
                return;
            }
            let key = get_giphy_key
                .as_ref()
                .and_then(|get| get())
                .unwrap_or_default();
            if key.trim().is_empty() {
                ui.set_wallet_gif_status("Simpan API key GIPHY gratis di Setelan dulu ya.".into());
                return;
            }
            let Some(search) = search_giphy.as_ref() else {
                ui.set_wallet_gif_status(
                    "Pencarian GIF hanya tersedia di aplikasi Android.".into(),
                );
                return;
            };
            prune_unselected_giphy_cache(&rt.borrow());
            ui.set_wallet_gif_results(ModelRc::new(VecModel::from(Vec::<GifSearchItem>::new())));
            ui.set_wallet_gif_status("Mencari GIF…".into());
            search(&query, &key);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_choose_wallet_gif(move |path| {
            let Some(ui) = weak.upgrade() else { return };
            let wallet_index = ui.get_card_customize_wallet_index().max(0) as usize;
            let source_path = PathBuf::from(path.as_str());
            let Some(files_dir) = rt.borrow().export_dir.parent().map(PathBuf::from) else {
                ui.set_wallet_gif_status("Folder privat Saku tidak tersedia.".into());
                return;
            };
            if !source_path.starts_with(files_dir.join("giphy")) {
                ui.set_wallet_gif_status(
                    "GIF hasil pencarian tidak tersimpan di folder privat Saku.".into(),
                );
                return;
            }
            let card_art_dir = files_dir.join("card-art");
            if let Err(error) = std::fs::create_dir_all(&card_art_dir) {
                ui.set_wallet_gif_status(format!("Folder kartu tidak bisa dibuat: {error}").into());
                return;
            }
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let saved_path = card_art_dir.join(format!("giphy_{wallet_index}_{unique}.gif"));
            if std::fs::copy(&source_path, &saved_path).is_err() {
                ui.set_wallet_gif_status("GIF belum bisa disimpan ke kartu. Coba lagi ya.".into());
                return;
            }
            let Some(image) = slint::Image::load_from_path(&saved_path).ok() else {
                let _ = std::fs::remove_file(&saved_path);
                ui.set_wallet_gif_status("GIF tidak bisa dibuka. Pilih GIF lain ya.".into());
                return;
            };
            let saved_path_text = saved_path.to_string_lossy().to_string();
            let result = {
                let mut state = rt.borrow_mut();
                let Some(wallet_id) = state
                    .store
                    .data
                    .wallet_accounts
                    .get(wallet_index)
                    .map(|wallet| wallet.id)
                else {
                    let _ = std::fs::remove_file(&saved_path);
                    return;
                };
                let snapshot = state.store.data.clone();
                let old_path = if let Some(wallet) = state
                    .store
                    .data
                    .wallet_accounts
                    .iter_mut()
                    .find(|wallet| wallet.id == wallet_id)
                {
                    let old_path = wallet.card_image_path.clone();
                    wallet.card_image_path = saved_path_text.clone();
                    old_path
                } else {
                    let _ = std::fs::remove_file(&saved_path);
                    return;
                };
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    let _ = std::fs::remove_file(&saved_path);
                    Err("GIF belum tersimpan di kartu. Coba lagi ya.".to_owned())
                } else {
                    state.wallet_card_images.insert(wallet_id, image);
                    remove_orphan_card_art(&state, &old_path);
                    Ok(())
                }
            };
            match result {
                Ok(()) => {
                    ui.set_card_customize_has_image(true);
                    refresh_ui(&ui, &rt.borrow());
                    show_toast(&ui, &rt, "GIF dipasang di kartu dompet ✨", 0);
                }
                Err(error) => show_toast(&ui, &rt, &error, 2),
            }
        });
    }

    {
        let save_giphy_key = platform.save_giphy_key.clone();
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_save_gif_api_key(move |raw_key| {
            let Some(ui) = weak.upgrade() else { return };
            let key = raw_key.trim().chars().take(160).collect::<String>();
            if let Some(save) = save_giphy_key.as_ref() {
                save(&key);
                ui.set_gif_api_key(key.into());
                show_toast(&ui, &rt, "Kunci GIPHY tersimpan di perangkat.", 0);
            } else {
                ui.set_gif_api_key(key.into());
                show_toast(&ui, &rt, "Kunci GIF hanya tersimpan di Android.", 2);
            }
        });
    }

    {
        let pick_receipt = platform.pick_receipt_photo.clone();
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_open_receipt_scan(move || {
            let Some(ui) = weak.upgrade() else { return };
            let wallet_index = rt
                .borrow()
                .store
                .data
                .wallet_accounts
                .iter()
                .position(|wallet| wallet.role == WalletRole::General)
                .unwrap_or(0);
            ui.set_receipt_wallet_index(wallet_index as i32);
            ui.set_receipt_amount("".into());
            ui.set_receipt_note("".into());
            ui.set_receipt_category_index(7);
            ui.set_receipt_is_scanning(false);
            ui.set_receipt_has_preview(false);
            ui.set_receipt_scan_text("".into());
            ui.set_receipt_scan_status("Pilih foto struk atau ambil gambar.".into());
            ui.set_show_receipt_scan_dialog(true);
        });
        let weak = ui.as_weak();
        ui.on_pick_receipt_photo(move |camera| {
            let Some(ui) = weak.upgrade() else { return };
            let Some(pick) = pick_receipt.as_ref() else {
                ui.set_receipt_scan_status(
                    "Kamera dan galeri tersedia di aplikasi Android.".into(),
                );
                return;
            };
            ui.set_receipt_scan_status(
                if camera {
                    "Membuka kamera…"
                } else {
                    "Pilih gambar struk atau screenshot…"
                }
                .into(),
            );
            pick(camera);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_save_receipt_scan(move || {
            let Some(ui) = weak.upgrade() else { return };
            let Some(amount) = parse_rupiah_input(&ui.get_receipt_amount()) else {
                ui.set_receipt_scan_status(
                    "Nominal belum terbaca dengan benar. Periksa lalu masukkan nominalnya.".into(),
                );
                return;
            };
            let wallet_index = ui.get_receipt_wallet_index().max(0) as usize;
            let note = ui.get_receipt_note();
            let category = wallet_category_label(ui.get_receipt_category_index());
            let result = {
                let mut state = rt.borrow_mut();
                let Some(wallet) = state
                    .store
                    .data
                    .wallet_accounts
                    .get(wallet_index)
                    .cloned()
                    .filter(|wallet| wallet.role == WalletRole::General)
                else {
                    ui.set_receipt_scan_status("Pilih dompet biasa yang masih aktif.".into());
                    return;
                };
                let snapshot = state.store.data.clone();
                if let Err(error) = record_wallet_entry(
                    &mut state.store.data,
                    wallet.id,
                    amount,
                    false,
                    &note,
                    category,
                    now_seconds(),
                ) {
                    state.store.data = snapshot;
                    Err(error)
                } else if state.store.save().is_err() {
                    state.store.data = snapshot;
                    Err("Transaksi belum tersimpan. Coba lagi ya.".to_owned())
                } else {
                    Ok(wallet.name)
                }
            };
            match result {
                Ok(wallet_name) => {
                    ui.set_show_receipt_scan_dialog(false);
                    ui.set_receipt_is_scanning(false);
                    ui.set_receipt_amount("".into());
                    ui.set_receipt_note("".into());
                    ui.set_receipt_scan_text("".into());
                    refresh_ui(&ui, &rt.borrow());
                    show_toast(
                        &ui,
                        &rt,
                        &format!("Pengeluaran dicatat di {wallet_name} ✓"),
                        0,
                    );
                }
                Err(error) => ui.set_receipt_scan_status(error.into()),
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_android_wallet_image_selected(move |wallet_id_text, path_text| {
            let Some(ui) = weak.upgrade() else { return };
            let Ok(wallet_id) = wallet_id_text.parse::<u64>() else {
                return;
            };
            let path = PathBuf::from(path_text.as_str());
            let allowed_root = rt.borrow().export_dir.parent().map(PathBuf::from);
            if !allowed_root
                .as_ref()
                .is_some_and(|root| path.starts_with(root))
            {
                show_toast(
                    &ui,
                    &rt,
                    "Gambar kartu harus berasal dari penyimpanan privat Saku.",
                    2,
                );
                return;
            }
            let Ok(image) = slint::Image::load_from_path(&path) else {
                show_toast(
                    &ui,
                    &rt,
                    "Format gambar belum bisa dibuka. Coba JPG, PNG, WebP, atau GIF.",
                    2,
                );
                return;
            };
            let result = {
                let mut state = rt.borrow_mut();
                let snapshot = state.store.data.clone();
                let Some(wallet) = state
                    .store
                    .data
                    .wallet_accounts
                    .iter_mut()
                    .find(|wallet| wallet.id == wallet_id)
                else {
                    return;
                };
                let old_path = wallet.card_image_path.clone();
                wallet.card_image_path = path.to_string_lossy().to_string();
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    let _ = std::fs::remove_file(&path);
                    Err("Gambar belum tersimpan ke kartu dompet.".to_owned())
                } else {
                    state.wallet_card_images.insert(wallet_id, image);
                    remove_orphan_card_art(&state, &old_path);
                    Ok(())
                }
            };
            match result {
                Ok(()) => {
                    ui.set_card_customize_has_image(true);
                    refresh_ui(&ui, &rt.borrow());
                    show_toast(&ui, &rt, "Gambar kartu dompet diperbarui ✨", 0);
                }
                Err(error) => show_toast(&ui, &rt, &error, 2),
            }
        });
    }

    #[cfg(target_os = "android")]
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let scan_sequence = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let scan_sequence_for_callback = std::sync::Arc::clone(&scan_sequence);
        ui.on_android_receipt_image_selected(move |path_text, preview_path_text| {
            let Some(ui) = weak.upgrade() else { return };
            let sequence = scan_sequence_for_callback
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                .wrapping_add(1);
            if path_text.is_empty() {
                ui.set_receipt_is_scanning(false);
                ui.set_receipt_scan_status(
                    "Foto belum diterima. Coba pilih gambar atau ambil foto lagi.".into(),
                );
                return;
            }
            let image_path = PathBuf::from(path_text.as_str());
            let preview_path = if preview_path_text.is_empty() {
                image_path.clone()
            } else {
                PathBuf::from(preview_path_text.as_str())
            };
            let path_is_private_receipt = rt.borrow().export_dir.parent().is_some_and(|root| {
                let receipts_dir = root.join("receipts");
                image_path.starts_with(&receipts_dir) && preview_path.starts_with(receipts_dir)
            });
            if !path_is_private_receipt {
                ui.set_receipt_is_scanning(false);
                ui.set_receipt_scan_status(
                    "File struk tidak tersimpan di folder privat Saku.".into(),
                );
                return;
            }
            ui.set_receipt_has_preview(false);
            ui.set_receipt_scan_text("".into());
            ui.set_receipt_amount("".into());
            ui.set_receipt_note("".into());
            let preview = slint::Image::load_from_path(&preview_path).unwrap_or_default();
            ui.set_receipt_preview(preview);
            ui.set_receipt_has_preview(true);
            ui.set_receipt_is_scanning(true);
            ui.set_receipt_scan_status("Menyiapkan foto dan membaca teks di perangkat…".into());
            let weak = ui.as_weak();
            let result_sequence = std::sync::Arc::clone(&scan_sequence_for_callback);
            std::thread::spawn(move || {
                let result = scan_receipt_image(&image_path);
                let _ = std::fs::remove_file(&image_path);
                let _ = std::fs::remove_file(&preview_path);
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    if result_sequence.load(std::sync::atomic::Ordering::Relaxed) != sequence {
                        return;
                    }
                    ui.set_receipt_is_scanning(false);
                    match result {
                        Ok((amount, note, category_index, raw_text)) => {
                            ui.set_receipt_amount(amount.into());
                            ui.set_receipt_note(note.into());
                            ui.set_receipt_category_index(category_index);
                            ui.set_receipt_scan_text(raw_text.into());
                            ui.set_receipt_scan_status(
                                "Hasil sudah terbaca. Cek nominal dan catatan sebelum mencatat."
                                    .into(),
                            );
                        }
                        Err(error) => {
                            ui.set_receipt_scan_text("".into());
                            ui.set_receipt_scan_status(error.into());
                        }
                    }
                });
            });
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_android_giphy_search_results(move |json, status| {
            let Some(ui) = weak.upgrade() else { return };
            let parsed = serde_json::from_str::<Vec<serde_json::Value>>(&json);
            let items = parsed
                .ok()
                .into_iter()
                .flatten()
                .take(8)
                .filter_map(|item| {
                    let path = item.get("path")?.as_str()?;
                    let preview_path = item
                        .get("preview_path")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or(path);
                    let preview =
                        slint::Image::load_from_path(&PathBuf::from(preview_path)).ok()?;
                    Some(GifSearchItem {
                        path: path.into(),
                        preview,
                    })
                })
                .collect::<Vec<_>>();
            let item_count = items.len();
            ui.set_wallet_gif_results(ModelRc::new(VecModel::from(items)));
            ui.set_wallet_gif_status(if item_count == 0 && !status.is_empty() {
                status
            } else if item_count == 0 {
                "GIF tidak ditemukan. Coba kata kunci lain.".into()
            } else {
                format!("{} GIF siap dipilih.", item_count).into()
            });
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_open_wallet_entry(move |wallet_index, is_income| {
            let Some(ui) = weak.upgrade() else { return };
            let is_general_wallet = {
                let state = rt.borrow();
                state
                    .store
                    .data
                    .wallet_accounts
                    .get(wallet_index.max(0) as usize)
                    .is_some_and(|wallet| wallet.role == WalletRole::General)
            };
            if !is_general_wallet {
                show_toast(&ui, &rt, "Pilih salah satu dompet biasa dulu ya.", 2);
                return;
            }
            rt.borrow_mut().reviewing_detected_tx_id = None;
            ui.set_selected_wallet_account_index(wallet_index);
            ui.set_wallet_entry_is_income(is_income);
            ui.set_wallet_entry_is_detected(false);
            ui.set_wallet_entry_amount("".into());
            ui.set_wallet_entry_note("".into());
            ui.set_wallet_entry_category_index(7);
            ui.set_wallet_entry_error("".into());
            ui.set_show_wallet_entry_dialog(true);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        ui.on_close_wallet_entry(move || {
            rt.borrow_mut().reviewing_detected_tx_id = None;
        });
    }

    // Open Edit Goal Dialog
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_open_edit_goal_dialog(move |goal_id| {
            let Some(ui) = weak.upgrade() else { return };
            let (goal_clone, now_secs) = {
                let mut state = rt.borrow_mut();
                state.deadline_modified = false;
                let Some(goal) = state
                    .store
                    .data
                    .goals
                    .iter()
                    .find(|g| g.id == goal_id as u64)
                else {
                    return;
                };
                (goal.clone(), now_seconds())
            };
            ui.set_goal_form_editing(true);
            ui.set_editing_goal_id(goal_clone.id as i32);
            ui.set_goal_name(goal_clone.name.into());
            ui.set_goal_target(goal_clone.target.to_string().into());
            ui.set_goal_icon_id(icon_to_index(&goal_clone.icon));
            ui.set_goal_accent_index(goal_clone.accent_index as i32);
            ui.set_goal_deadline_choice(choice_from_deadline(goal_clone.deadline_at, now_secs));
            ui.set_amount_preview(format_rupiah(goal_clone.target).into());
            ui.set_form_error("".into());
            update_goal_simulation(&ui, &rt.borrow().store.data);
            ui.set_show_goal_dialog(true);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_goal_deadline_changed(move |_| {
            rt.borrow_mut().deadline_modified = true;
            if let Some(ui) = weak.upgrade() {
                update_goal_simulation(&ui, &rt.borrow().store.data);
            }
        });
    }

    // Open Recurring Plan Dialog
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_open_plan_dialog(move || {
            let Some(ui) = weak.upgrade() else { return };
            let state = rt.borrow();
            if ordered_active_goals(&state.store.data).is_empty() {
                drop(state);
                show_toast(
                    &ui,
                    &rt,
                    "Buat minimal satu target aktif terlebih dahulu.",
                    2,
                );
                return;
            }
            ui.set_selected_goal_index(0);
            ui.set_selected_wallet_index(state.store.data.default_wallet.to_index());
            ui.set_plan_name("".into());
            ui.set_plan_amount("50000".into());
            ui.set_plan_freq_index(1);
            ui.set_plan_due_now(true);
            ui.set_amount_preview(format_rupiah(50_000).into());
            ui.set_form_error("".into());
            ui.set_show_plan_dialog(true);
        });
    }

    // Open PIN Setup Dialog
    {
        let weak = ui.as_weak();
        ui.on_open_pin_setup_dialog(move || {
            let Some(ui) = weak.upgrade() else { return };
            ui.set_pin_current("".into());
            ui.set_pin_new("".into());
            ui.set_pin_confirm("".into());
            ui.set_form_error("".into());
            ui.set_show_pin_setup_dialog(true);
        });
    }

    // Create Starter Goal (1-tap template)
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_create_starter_goal(move |name, target_str, icon_id, accent| {
            let Some(ui) = weak.upgrade() else { return };
            let target = parse_rupiah_input(&target_str).unwrap_or(1_000_000);
            {
                let mut state = rt.borrow_mut();
                let snapshot = state.store.data.clone();
                if let Err(err) = add_goal(
                    &mut state.store.data,
                    &name,
                    target,
                    index_to_icon(icon_id),
                    accent.clamp(0, 5) as u8,
                    0,
                    now_seconds(),
                ) {
                    show_toast(&ui, &rt, err, 2);
                    return;
                }
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    show_toast(&ui, &rt, "Gagal menyimpan target baru.", 2);
                    return;
                }
            }
            refresh_ui(&ui, &rt.borrow());
            trigger_mascot_hop(&ui, &rt);
            trigger_mascot_mood(&ui, &rt, 1, 1_800);
            show_toast(&ui, &rt, &format!("Target \"{name}\" siap dikejar! ✨"), 0);
        });
    }

    // Save Deposit
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let dismiss_tx_android = platform.dismiss_detected_tx.clone();
        ui.on_save_deposit(move || {
            let Some(ui) = weak.upgrade() else { return };
            let raw = ui.get_deposit_amount();
            let Some(amount) = parse_rupiah_input(&raw) else {
                ui.set_form_error("Masukkan nominal angka yang valid ya.".into());
                return;
            };
            let note = ui.get_deposit_note();
            let sel_idx = ui.get_selected_goal_index();
            let wallet = WalletKind::from_index(ui.get_selected_wallet_index());

            let outcome = {
                let mut state = rt.borrow_mut();
                let Some(goal_id) = active_goal_id_at_index(&state.store.data, sel_idx) else {
                    ui.set_form_error("Buat target aktif dulu sebelum mulai nabung.".into());
                    return;
                };
                let snapshot = state.store.data.clone();
                state.store.data.default_wallet = wallet;
                let res = match record_deposit(
                    &mut state.store.data,
                    goal_id,
                    amount,
                    &note,
                    wallet,
                    now_seconds(),
                ) {
                    Ok(out) => out,
                    Err(err) => {
                        state.store.data = snapshot;
                        ui.set_form_error(err.into());
                        return;
                    }
                };
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    ui.set_form_error("Belum bisa menyimpan data. Coba lagi ya.".into());
                    return;
                }
                res
            };

            ui.set_show_save_dialog(false);
            ui.global::<Theme>().invoke_dismiss_soft_keyboard();
            ui.set_deposit_amount("".into());
            ui.set_deposit_note("".into());
            ui.set_amount_preview("".into());
            if let Some(tx_id) = rt.borrow_mut().reviewing_detected_tx_id.take() {
                rt.borrow_mut().detected_txs.retain(|t| t.id != tx_id);
                if let Some(ref dismisser) = dismiss_tx_android {
                    dismisser(&tx_id);
                }
            }
            refresh_ui(&ui, &rt.borrow());
            show_deposit_outcome_toast(&ui, &rt, &outcome, amount);
        });
    }

    // Save Withdrawal
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let dismiss_tx_android = platform.dismiss_detected_tx.clone();
        ui.on_save_withdrawal(move || {
            let Some(ui) = weak.upgrade() else { return };
            let raw = ui.get_deposit_amount();
            let Some(amount) = parse_rupiah_input(&raw) else {
                ui.set_form_error("Masukkan nominal angka yang valid ya.".into());
                return;
            };
            let note = ui.get_deposit_note();
            let sel_idx = ui.get_selected_goal_index();
            let wallet = WalletKind::from_index(ui.get_selected_wallet_index());

            let (goal_name, level_down, new_level) = {
                let mut state = rt.borrow_mut();
                let Some(goal_id) = active_goal_id_at_index(&state.store.data, sel_idx) else {
                    ui.set_form_error("Target tidak ditemukan.".into());
                    return;
                };
                let snapshot = state.store.data.clone();
                let res = match record_withdrawal(
                    &mut state.store.data,
                    goal_id,
                    amount,
                    &note,
                    wallet,
                    now_seconds(),
                ) {
                    Ok(out) => out,
                    Err(err) => {
                        ui.set_form_error(err.into());
                        return;
                    }
                };
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    ui.set_form_error("Pengeluaran belum tersimpan.".into());
                    return;
                }
                res
            };

            ui.set_show_withdraw_dialog(false);
            ui.global::<Theme>().invoke_dismiss_soft_keyboard();
            ui.set_deposit_amount("".into());
            ui.set_deposit_note("".into());
            ui.set_amount_preview("".into());
            if let Some(tx_id) = rt.borrow_mut().reviewing_detected_tx_id.take() {
                rt.borrow_mut().detected_txs.retain(|t| t.id != tx_id);
                if let Some(ref dismisser) = dismiss_tx_android {
                    dismisser(&tx_id);
                }
            }
            refresh_ui(&ui, &rt.borrow());

            let msg = if level_down {
                format!(
                    "Pengeluaran dicatat. Saku sekarang Lv. {new_level} · {}",
                    mascot_stage_name(new_level)
                )
            } else {
                format!("−{} dicatat dari {}", format_rupiah(amount), goal_name)
            };
            show_toast(&ui, &rt, &msg, 3);
        });
    }

    // Save Transfer
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_save_wallet_account(move || {
            let Some(ui) = weak.upgrade() else { return };
            let raw_name = ui.get_wallet_name_text();
            let result = {
                let mut state = rt.borrow_mut();
                let snapshot = state.store.data.clone();
                match add_wallet_account(&mut state.store.data, &raw_name) {
                    Ok(id) => {
                        let name = state
                            .store
                            .data
                            .wallet_accounts
                            .iter()
                            .find(|wallet| wallet.id == id)
                            .map(|wallet| wallet.name.clone())
                            .unwrap_or_else(|| raw_name.to_string());
                        if state.store.save().is_err() {
                            state.store.data = snapshot;
                            Err("Dompet belum tersimpan. Coba lagi ya.".to_owned())
                        } else {
                            Ok(name)
                        }
                    }
                    Err(err) => Err(err),
                }
            };
            match result {
                Ok(name) => {
                    ui.set_show_wallet_create_dialog(false);
                    ui.set_wallet_name_text("".into());
                    ui.set_wallet_entry_error("".into());
                    ui.global::<Theme>().invoke_dismiss_soft_keyboard();
                    refresh_ui(&ui, &rt.borrow());
                    show_toast(&ui, &rt, &format!("Dompet {name} siap dipakai."), 0);
                }
                Err(err) => ui.set_wallet_entry_error(err.into()),
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let dismiss_tx_android = platform.dismiss_detected_tx.clone();
        ui.on_save_wallet_entry(move || {
            let Some(ui) = weak.upgrade() else { return };
            let Some(amount) = parse_rupiah_input(&ui.get_wallet_entry_amount()) else {
                ui.set_wallet_entry_error("Masukkan nominal angka yang valid ya.".into());
                return;
            };
            let note = ui.get_wallet_entry_note();
            let category = wallet_category_label(ui.get_wallet_entry_category_index());
            let wallet_index = ui.get_selected_wallet_account_index();
            let is_income = ui.get_wallet_entry_is_income();

            let result = {
                let mut state = rt.borrow_mut();
                let Some(wallet) = state
                    .store
                    .data
                    .wallet_accounts
                    .get(wallet_index.max(0) as usize)
                    .cloned()
                    .filter(|wallet| wallet.role == WalletRole::General)
                else {
                    ui.set_wallet_entry_error("Pilih dompet biasa yang masih aktif.".into());
                    return;
                };
                let snapshot = state.store.data.clone();
                if let Err(err) = record_wallet_entry(
                    &mut state.store.data,
                    wallet.id,
                    amount,
                    is_income,
                    &note,
                    category,
                    now_seconds(),
                ) {
                    state.store.data = snapshot;
                    ui.set_wallet_entry_error(err.into());
                    return;
                }
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    ui.set_wallet_entry_error(
                        "Perubahan saldo belum tersimpan. Coba lagi ya.".into(),
                    );
                    return;
                }
                let detected_id = state.reviewing_detected_tx_id.take();
                if let Some(ref id) = detected_id {
                    state.detected_txs.retain(|tx| &tx.id != id);
                }
                (wallet.name, detected_id)
            };

            ui.set_show_wallet_entry_dialog(false);
            ui.set_wallet_entry_amount("".into());
            ui.set_wallet_entry_note("".into());
            ui.set_wallet_entry_error("".into());
            ui.set_wallet_entry_is_detected(false);
            ui.global::<Theme>().invoke_dismiss_soft_keyboard();
            if let Some(ref tx_id) = result.1
                && let Some(ref dismisser) = dismiss_tx_android
            {
                dismisser(tx_id);
            }
            refresh_ui(&ui, &rt.borrow());
            let message = if is_income {
                format!("+{} ditambahkan ke {}.", format_rupiah(amount), result.0)
            } else {
                format!("−{} dicatat di {}.", format_rupiah(amount), result.0)
            };
            show_toast(&ui, &rt, &message, if is_income { 0 } else { 3 });
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let dismiss_tx_android = platform.dismiss_detected_tx.clone();
        ui.on_ignore_detected_expense(move || {
            let Some(ui) = weak.upgrade() else { return };
            let tx_id = {
                let mut state = rt.borrow_mut();
                let id = state.reviewing_detected_tx_id.take();
                if let Some(ref id) = id {
                    state.detected_txs.retain(|tx| &tx.id != id);
                }
                id
            };
            if let Some(ref id) = tx_id
                && let Some(ref dismisser) = dismiss_tx_android
            {
                dismisser(id);
            }
            ui.set_show_wallet_entry_dialog(false);
            ui.set_wallet_entry_amount("".into());
            ui.set_wallet_entry_note("".into());
            ui.set_wallet_entry_error("".into());
            ui.set_wallet_entry_is_detected(false);
            ui.global::<Theme>().invoke_dismiss_soft_keyboard();
            refresh_ui(&ui, &rt.borrow());
            show_toast(&ui, &rt, "Transaksi diabaikan.", 3);
        });
    }

    // Save Transfer
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let dismiss_tx_android = platform.dismiss_detected_tx.clone();
        ui.on_save_transfer(move || {
            let Some(ui) = weak.upgrade() else { return };
            let raw = ui.get_deposit_amount();
            let Some(amount) = parse_rupiah_input(&raw) else {
                ui.set_form_error("Masukkan nominal transfer yang valid.".into());
                return;
            };
            let note = ui.get_deposit_note();
            let from_idx = ui.get_transfer_from_index();
            let to_idx = ui.get_transfer_to_index();

            let (from_name, to_name) = {
                let mut state = rt.borrow_mut();
                let Some(from_id) = active_goal_id_at_index(&state.store.data, from_idx) else {
                    ui.set_form_error("Target asal tidak ditemukan.".into());
                    return;
                };
                let Some(to_id) = active_goal_id_at_index(&state.store.data, to_idx) else {
                    ui.set_form_error("Target tujuan tidak ditemukan.".into());
                    return;
                };
                let snapshot = state.store.data.clone();
                let res = match record_transfer(
                    &mut state.store.data,
                    from_id,
                    to_id,
                    amount,
                    &note,
                    now_seconds(),
                ) {
                    Ok(out) => out,
                    Err(err) => {
                        ui.set_form_error(err.into());
                        return;
                    }
                };
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    ui.set_form_error("Transfer gagal disimpan.".into());
                    return;
                }
                res
            };

            ui.set_show_transfer_dialog(false);
            ui.global::<Theme>().invoke_dismiss_soft_keyboard();
            ui.set_deposit_amount("".into());
            ui.set_deposit_note("".into());
            ui.set_amount_preview("".into());
            if let Some(tx_id) = rt.borrow_mut().reviewing_detected_tx_id.take() {
                rt.borrow_mut().detected_txs.retain(|t| t.id != tx_id);
                if let Some(ref dismisser) = dismiss_tx_android {
                    dismisser(&tx_id);
                }
            }
            refresh_ui(&ui, &rt.borrow());
            show_toast(
                &ui,
                &rt,
                &format!(
                    "{} dipindah: {} → {}",
                    format_rupiah(amount),
                    from_name,
                    to_name
                ),
                3,
            );
        });
    }

    // Submit Create / Edit Goal Form
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_submit_goal_form(move || {
            let Some(ui) = weak.upgrade() else { return };
            let name = ui.get_goal_name();
            let Some(target) = parse_rupiah_input(&ui.get_goal_target()) else {
                ui.set_form_error("Isi nominal target dengan angka yang valid.".into());
                return;
            };
            let icon = index_to_icon(ui.get_goal_icon_id());
            let accent = ui.get_goal_accent_index().clamp(0, 5) as u8;
            let deadline_choice = ui.get_goal_deadline_choice();
            let editing = ui.get_goal_form_editing();
            let editing_id = ui.get_editing_goal_id().max(0) as u64;
            let now_secs = now_seconds();

            {
                let mut state = rt.borrow_mut();
                let deadline_modified = state.deadline_modified;
                let snapshot = state.store.data.clone();
                let res = if editing {
                    update_goal(
                        &mut state.store.data,
                        editing_id,
                        &name,
                        target,
                        icon,
                        accent,
                        deadline_choice,
                        deadline_modified,
                        now_secs,
                    )
                } else {
                    add_goal(
                        &mut state.store.data,
                        &name,
                        target,
                        icon,
                        accent,
                        deadline_choice,
                        now_secs,
                    )
                    .map(|_| ())
                };
                if let Err(err) = res {
                    ui.set_form_error(err.into());
                    return;
                }
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    ui.set_form_error("Target belum tersimpan. Coba lagi ya.".into());
                    return;
                }
            }

            ui.set_show_goal_dialog(false);
            ui.global::<Theme>().invoke_dismiss_soft_keyboard();
            ui.set_amount_preview("".into());
            refresh_ui(&ui, &rt.borrow());
            trigger_mascot_mood(&ui, &rt, 1, 1_600);
            show_toast(
                &ui,
                &rt,
                if editing {
                    "Perubahan target disimpan ✨"
                } else {
                    "Target baru siap dikejar! ✨"
                },
                0,
            );
        });
    }

    // Pin / Lock / Archive Goal
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_toggle_pin_goal(move |goal_id| {
            let Some(ui) = weak.upgrade() else { return };
            let pinned = {
                let mut state = rt.borrow_mut();
                let snapshot = state.store.data.clone();
                let Some(pinned) = toggle_pin_goal(&mut state.store.data, goal_id.max(0) as u64)
                else {
                    return;
                };
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    return;
                }
                pinned
            };
            refresh_ui(&ui, &rt.borrow());
            show_toast(
                &ui,
                &rt,
                if pinned {
                    "Target disematkan ke utama ★"
                } else {
                    "Semat target dilepas"
                },
                3,
            );
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_toggle_lock_goal(move |goal_id| {
            let Some(ui) = weak.upgrade() else { return };
            let locked = {
                let mut state = rt.borrow_mut();
                let snapshot = state.store.data.clone();
                let Some(locked) = toggle_lock_goal(&mut state.store.data, goal_id.max(0) as u64)
                else {
                    return;
                };
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    return;
                }
                locked
            };
            refresh_ui(&ui, &rt.borrow());
            show_toast(
                &ui,
                &rt,
                if locked {
                    "Target dikunci! Saldo tidak bisa ditarik dulu 🔒"
                } else {
                    "Kunci target dibuka 🔓"
                },
                3,
            );
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_toggle_archive_goal(move |goal_id| {
            let Some(ui) = weak.upgrade() else { return };
            let archived = {
                let mut state = rt.borrow_mut();
                let snapshot = state.store.data.clone();
                let Some(archived) =
                    toggle_archive_goal(&mut state.store.data, goal_id.max(0) as u64)
                else {
                    return;
                };
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    return;
                }
                archived
            };
            refresh_ui(&ui, &rt.borrow());
            show_toast(
                &ui,
                &rt,
                if archived {
                    "Target dipindahkan ke Arsip 📦"
                } else {
                    "Target dipulihkan ke papan aktif ✨"
                },
                3,
            );
        });
    }

    // Recurring Savings Plans
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_save_recurring_plan(move || {
            let Some(ui) = weak.upgrade() else { return };
            let name = ui.get_plan_name();
            let Some(amount) = parse_rupiah_input(&ui.get_plan_amount()) else {
                ui.set_form_error("Isi nominal rencana rutin dengan angka yang valid.".into());
                return;
            };
            let sel_idx = ui.get_selected_goal_index();
            let freq = RecurrenceFreq::from_index(ui.get_plan_freq_index());
            let wallet = WalletKind::from_index(ui.get_selected_wallet_index());
            let due_now = ui.get_plan_due_now();

            {
                let mut state = rt.borrow_mut();
                let Some(goal_id) = active_goal_id_at_index(&state.store.data, sel_idx) else {
                    ui.set_form_error("Pilih target aktif terlebih dahulu.".into());
                    return;
                };
                let snapshot = state.store.data.clone();
                if let Err(err) = add_recurring_plan(
                    &mut state.store.data,
                    &name,
                    goal_id,
                    amount,
                    wallet,
                    freq,
                    due_now,
                    now_seconds(),
                ) {
                    ui.set_form_error(err.into());
                    return;
                }
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    ui.set_form_error("Gagal menyimpan rencana rutin.".into());
                    return;
                }
            }

            ui.set_show_plan_dialog(false);
            ui.global::<Theme>().invoke_dismiss_soft_keyboard();
            ui.set_amount_preview("".into());
            refresh_ui(&ui, &rt.borrow());
            show_toast(&ui, &rt, "Rencana nabung rutin aktif! 📅", 0);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_execute_recurring_plan(move |plan_id| {
            let Some(ui) = weak.upgrade() else { return };
            let pid = plan_id.max(0) as u64;
            let (outcome, amount) = {
                let mut state = rt.borrow_mut();
                let amount = state
                    .store
                    .data
                    .recurring_plans
                    .iter()
                    .find(|p| p.id == pid)
                    .map(|p| p.amount)
                    .unwrap_or(0);
                let snapshot = state.store.data.clone();
                let outcome =
                    match execute_recurring_plan(&mut state.store.data, pid, now_seconds()) {
                        Ok(out) => out,
                        Err(err) => {
                            show_toast(&ui, &rt, err, 2);
                            return;
                        }
                    };
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    show_toast(&ui, &rt, "Gagal menyimpan setoran rutin.", 2);
                    return;
                }
                (outcome, amount)
            };
            refresh_ui(&ui, &rt.borrow());
            show_deposit_outcome_toast(&ui, &rt, &outcome, amount);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_skip_recurring_plan(move |plan_id| {
            let Some(ui) = weak.upgrade() else { return };
            let pid = plan_id.max(0) as u64;
            {
                let mut state = rt.borrow_mut();
                let snapshot = state.store.data.clone();
                if let Err(err) = skip_recurring_plan(&mut state.store.data, pid, now_seconds()) {
                    show_toast(&ui, &rt, err, 2);
                    return;
                }
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    return;
                }
            }
            refresh_ui(&ui, &rt.borrow());
            show_toast(&ui, &rt, "Jadwal digeser ke periode berikutnya.", 3);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_toggle_recurring_plan(move |plan_id| {
            let Some(ui) = weak.upgrade() else { return };
            let pid = plan_id.max(0) as u64;
            let active = {
                let mut state = rt.borrow_mut();
                let snapshot = state.store.data.clone();
                let Some(active) = toggle_recurring_plan(&mut state.store.data, pid) else {
                    return;
                };
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    return;
                }
                active
            };
            refresh_ui(&ui, &rt.borrow());
            show_toast(
                &ui,
                &rt,
                if active {
                    "Jadwal rutin diaktifkan 📅"
                } else {
                    "Jadwal rutin dijeda"
                },
                3,
            );
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_request_delete_plan(move |plan_id| {
            let Some(ui) = weak.upgrade() else { return };
            let pid = plan_id.max(0) as u64;
            rt.borrow_mut().pending_confirm = PendingConfirm::DeletePlan(pid);
            ui.set_confirm_title("Hapus Rencana Rutin?".into());
            ui.set_confirm_message("Jadwal pengingat nabung rutin ini akan dihapus.".into());
            ui.set_confirm_button_label("Hapus".into());
            ui.set_confirm_destructive(true);
            ui.set_show_confirm_dialog(true);
        });
    }

    // Security PIN Setup & Lock Screen Callbacks
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_save_pin_setup(move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut current = ui.get_pin_current().to_string();
            let mut new_pin = ui.get_pin_new().trim().to_owned();
            let mut confirm = ui.get_pin_confirm().trim().to_owned();

            if new_pin != confirm {
                zeroize_string(&mut current);
                zeroize_string(&mut new_pin);
                zeroize_string(&mut confirm);
                ui.set_form_error("Konfirmasi PIN baru belum cocok.".into());
                return;
            }

            let res = {
                let mut state = rt.borrow_mut();
                let had_pin = state.store.is_pin_enabled();
                state
                    .store
                    .enable_or_change_pin(if had_pin { Some(&current) } else { None }, &new_pin)
            };
            zeroize_string(&mut current);
            zeroize_string(&mut new_pin);
            zeroize_string(&mut confirm);

            if let Err(err) = res {
                ui.set_form_error(err.into());
                return;
            }

            ui.set_show_pin_setup_dialog(false);
            ui.global::<Theme>().invoke_dismiss_soft_keyboard();
            ui.set_pin_current("".into());
            ui.set_pin_new("".into());
            ui.set_pin_confirm("".into());
            refresh_ui(&ui, &rt.borrow());
            show_toast(
                &ui,
                &rt,
                "Brankas terenkripsi ChaCha20-Poly1305 aktif! 🔐",
                0,
            );
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_disable_pin_setup(move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut current = ui.get_pin_current().to_string();
            let res = rt.borrow_mut().store.disable_pin(&current);
            zeroize_string(&mut current);
            if let Err(err) = res {
                ui.set_form_error(err.into());
                return;
            }
            ui.set_show_pin_setup_dialog(false);
            ui.global::<Theme>().invoke_dismiss_soft_keyboard();
            ui.set_pin_current("".into());
            ui.set_pin_new("".into());
            ui.set_pin_confirm("".into());
            refresh_ui(&ui, &rt.borrow());
            show_toast(&ui, &rt, "Kunci PIN dinonaktifkan.", 3);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_lock_app_now(move || {
            let Some(ui) = weak.upgrade() else { return };
            if !rt.borrow().store.is_pin_enabled() {
                show_toast(&ui, &rt, "Pasang PIN dulu di Setelan untuk mengunci.", 2);
                return;
            }
            lock_ui_session(&ui, &rt);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_pin_digit(move |digit| {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = rt.borrow_mut();
            if state.pin_buffer.len() < 6 && digit.chars().all(|c| c.is_ascii_digit()) {
                state.pin_buffer.push_str(&digit);
                ui.set_pin_input_len(state.pin_buffer.len() as i32);
                let now = now_seconds();
                if state.store.data.pin_lockout_until <= now {
                    ui.set_pin_lock_error("".into());
                }
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_pin_backspace(move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = rt.borrow_mut();
            state.pin_buffer.pop();
            ui.set_pin_input_len(state.pin_buffer.len() as i32);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_pin_clear(move || {
            let Some(ui) = weak.upgrade() else { return };
            let mut state = rt.borrow_mut();
            zeroize_string(&mut state.pin_buffer);
            ui.set_pin_input_len(0);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_pin_submit(move || {
            let Some(ui) = weak.upgrade() else { return };
            let now = now_seconds();
            let mut pin = {
                let mut state = rt.borrow_mut();
                core::mem::take(&mut state.pin_buffer)
            };
            ui.set_pin_input_len(0);

            let res = rt.borrow_mut().store.unlock_with_pin(&pin, now);
            zeroize_string(&mut pin);

            match res {
                Ok(()) => {
                    ui.set_pin_lock_error("".into());
                    ui.set_is_locked(false);
                    sync_settings_drafts(&ui, &rt.borrow().store.data);
                    refresh_ui(&ui, &rt.borrow());
                    show_toast(&ui, &rt, "Brankas Saku terbuka 🔓", 0);
                    let pending_json = rt.borrow_mut().pending_import_json.take();
                    if let Some(raw_json) = pending_json {
                        ui.set_import_text(raw_json.into());
                        ui.set_import_pin("".into());
                        ui.set_import_needs_pin(false);
                        ui.set_import_status_text("".into());
                        ui.set_import_status_is_error(false);
                        ui.set_show_import_export_dialog(true);
                        handle_import_submit(&ui, &rt);
                    }
                    let pending_open_tx = rt.borrow_mut().pending_open_detected_tx_id.take();
                    if let Some(tx_id) = pending_open_tx {
                        open_detected_tx_modal(&ui, &rt, &tx_id);
                    }
                }
                Err(msg) => {
                    ui.set_pin_lock_error(msg.into());
                }
            }
        });
    }

    // Confirmation requests
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_request_delete_goal(move |goal_id| {
            let Some(ui) = weak.upgrade() else { return };
            let gid = goal_id.max(0) as u64;
            let name = rt
                .borrow()
                .store
                .data
                .goals
                .iter()
                .find(|g| g.id == gid)
                .map(|g| g.name.clone())
                .unwrap_or_else(|| "target ini".into());
            rt.borrow_mut().pending_confirm = PendingConfirm::DeleteGoal(gid);
            ui.set_confirm_title("Hapus Target?".into());
            ui.set_confirm_message(
                format!("Target \"{name}\" akan dihapus permanen. Tips: gunakan Arsip jika hanya ingin menyembunyikan.")
                    .into(),
            );
            ui.set_confirm_button_label("Hapus".into());
            ui.set_confirm_destructive(true);
            ui.set_show_confirm_dialog(true);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_request_delete_entry(move |entry_id| {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().pending_confirm = PendingConfirm::DeleteEntry(entry_id.max(0) as u64);
            ui.set_confirm_title("Batalkan Transaksi?".into());
            ui.set_confirm_message(
                "Catatan ini akan dihapus dan saldo target otomatis disesuaikan kembali.".into(),
            );
            ui.set_confirm_button_label("Batalkan".into());
            ui.set_confirm_destructive(true);
            ui.set_show_confirm_dialog(true);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_request_reset_data(move || {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().pending_confirm = PendingConfirm::ResetData;
            ui.set_confirm_title("Reset Semua Data?".into());
            ui.set_confirm_message(
                "Semua target, rencana rutin, dan riwayat akan dihapus. Profil, tema, dan PIN tetap aman."
                    .into(),
            );
            ui.set_confirm_button_label("Reset".into());
            ui.set_confirm_destructive(true);
            ui.set_show_confirm_dialog(true);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_request_load_demo(move || {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().pending_confirm = PendingConfirm::LoadDemo;
            ui.set_confirm_title("Muat Data Demo?".into());
            ui.set_confirm_message(
                "Ini akan mengganti daftar target & riwayat saat ini dengan contoh target, dompet, dan rencana rutin."
                    .into(),
            );
            ui.set_confirm_button_label("Muat Demo".into());
            ui.set_confirm_destructive(false);
            ui.set_show_confirm_dialog(true);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_request_restore_backup(move |filename| {
            let Some(ui) = weak.upgrade() else { return };
            let fname = filename.to_string();
            rt.borrow_mut().pending_confirm = PendingConfirm::RestoreBackup(fname.clone());
            ui.set_confirm_title("Pulihkan Cadangan?".into());
            ui.set_confirm_message(
                format!("Data sekarang akan dicadangkan otomatis sebelum memulihkan \"{fname}\". Lanjutkan?")
                    .into(),
            );
            ui.set_confirm_button_label("Pulihkan".into());
            ui.set_confirm_destructive(false);
            ui.set_show_confirm_dialog(true);
        });
    }

    // Confirm Action
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_confirm_action(move || {
            let Some(ui) = weak.upgrade() else { return };
            let action = {
                let mut state = rt.borrow_mut();
                let act = state.pending_confirm.clone();
                state.pending_confirm = PendingConfirm::None;
                act
            };
            ui.set_show_confirm_dialog(false);

            let message: Option<(String, i32)> = {
                let mut state = rt.borrow_mut();
                let export_dir = state.export_dir.clone();
                let snapshot = state.store.data.clone();
                let res_msg = match action {
                    PendingConfirm::None => None,
                    PendingConfirm::DeleteGoal(gid) => {
                        match delete_goal(&mut state.store.data, gid) {
                            Ok(_) => Some(("Target berhasil dihapus".into(), 3)),
                            Err(e) => {
                                show_toast(&ui, &rt, e, 2);
                                return;
                            }
                        }
                    }
                    PendingConfirm::DeleteEntry(eid) => {
                        match delete_entry(&mut state.store.data, eid) {
                            Ok(_) => Some(("Transaksi dibatalkan & saldo disesuaikan".into(), 3)),
                            Err(e) => {
                                show_toast(&ui, &rt, e, 2);
                                return;
                            }
                        }
                    }
                    PendingConfirm::DeletePlan(pid) => {
                        match delete_recurring_plan(&mut state.store.data, pid) {
                            Ok(_) => Some(("Rencana nabung rutin dihapus".into(), 3)),
                            Err(e) => {
                                show_toast(&ui, &rt, e, 2);
                                return;
                            }
                        }
                    }
                    PendingConfirm::RestoreBackup(fname) => {
                        match state.store.restore_backup(&export_dir, &fname) {
                            Ok(count) => {
                                Some((format!("Cadangan dipulihkan ({count} target) ✨"), 1))
                            }
                            Err(e) => {
                                show_toast(&ui, &rt, &e, 2);
                                return;
                            }
                        }
                    }
                    PendingConfirm::ResetData => {
                        reset_all_data(&mut state.store.data);
                        Some(("Semua data tabungan telah direset".into(), 3))
                    }
                    PendingConfirm::LoadDemo => {
                        load_demo_data(&mut state.store.data, now_seconds());
                        Some(("Data demo dimuat! Jelajahi semua fitur ✨".into(), 1))
                    }
                };
                if res_msg.is_some() && state.store.save().is_err() {
                    state.store.data = snapshot;
                    show_toast(&ui, &rt, "Gagal menyimpan perubahan.", 2);
                    return;
                }
                res_msg
            };

            refresh_ui(&ui, &rt.borrow());
            sync_settings_drafts(&ui, &rt.borrow().store.data);
            if let Some((msg, kind)) = message {
                show_toast(&ui, &rt, &msg, kind);
            }
        });
    }

    // Filters, search & selection callbacks
    {
        let weak = ui.as_weak();
        ui.on_set_goal_subtab(move |subtab| {
            if let Some(ui) = weak.upgrade() {
                ui.set_goal_subtab(subtab);
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_set_goal_filter(move |filter| {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().goal_filter = filter;
            ui.set_goal_filter(filter);
            refresh_ui(&ui, &rt.borrow());
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_set_history_filter(move |filter| {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().history_filter = filter;
            ui.set_history_filter(filter);
            refresh_ui(&ui, &rt.borrow());
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_set_history_period(move |period| {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().history_period = period;
            ui.set_history_period(period);
            refresh_ui(&ui, &rt.borrow());
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_set_history_search(move |query| {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().history_search = query.to_string();
            refresh_ui(&ui, &rt.borrow());
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_set_history_subtab(move |subtab| {
            if let Some(ui) = weak.upgrade() {
                ui.set_history_subtab(subtab);
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_set_wallet_stats_period(move |period| {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().wallet_stats_period = period.clamp(0, 1);
            refresh_ui(&ui, &rt.borrow());
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_set_wallet_stats_wallet_filter(move |filter| {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().wallet_stats_wallet_filter = filter.max(-1);
            refresh_ui(&ui, &rt.borrow());
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_select_week_day(move |idx| {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().selected_week_day = idx.clamp(0, 6) as usize;
            refresh_ui(&ui, &rt.borrow());
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_update_amount_preview(move |raw| {
            if let Some(ui) = weak.upgrade() {
                let preview = parse_rupiah_input(&raw)
                    .map(format_rupiah)
                    .unwrap_or_default();
                ui.set_amount_preview(preview.into());
                if ui.get_show_goal_dialog() {
                    update_goal_simulation(&ui, &rt.borrow().store.data);
                }
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_select_deposit_goal(move |_| {
            if let Some(ui) = weak.upgrade() {
                sync_selected_goal_amounts(&ui, &rt.borrow().store.data);
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_select_transfer_from(move |from_idx| {
            if let Some(ui) = weak.upgrade() {
                let state = rt.borrow();
                let count = ordered_active_goals(&state.store.data).len();
                let cur_to = ui.get_transfer_to_index().max(0) as usize;
                let next_to = resolve_distinct_index(from_idx.max(0) as usize, cur_to, count);
                if next_to != cur_to {
                    ui.set_transfer_to_index(next_to as i32);
                }
                ui.set_form_error("".into());
                sync_selected_goal_amounts(&ui, &state.store.data);
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_select_transfer_to(move |to_idx| {
            if let Some(ui) = weak.upgrade() {
                let state = rt.borrow();
                let count = ordered_active_goals(&state.store.data).len();
                let cur_from = ui.get_transfer_from_index().max(0) as usize;
                let next_from = resolve_distinct_index(to_idx.max(0) as usize, cur_from, count);
                if next_from != cur_from {
                    ui.set_transfer_from_index(next_from as i32);
                }
                ui.set_form_error("".into());
                sync_selected_goal_amounts(&ui, &state.store.data);
            }
        });
    }

    // Export Backup JSON
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let dir = export_dir.clone();
        ui.on_export_backup(move || {
            let Some(ui) = weak.upgrade() else { return };
            match rt.borrow().store.export_backup(&dir) {
                Ok(saved_path) => {
                    let name = saved_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("backup.json")
                        .to_owned();
                    refresh_ui(&ui, &rt.borrow());
                    show_toast(&ui, &rt, &format!("Backup tersimpan: {name}"), 0);
                }
                Err(_) => {
                    show_toast(&ui, &rt, "Gagal membuat file backup.", 2);
                }
            }
        });
    }

    // Export CSV
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let dir = export_dir;
        ui.on_export_csv(move || {
            let Some(ui) = weak.upgrade() else { return };
            match rt.borrow().store.export_csv(&dir) {
                Ok(saved_path) => {
                    let name = saved_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("transaksi.csv")
                        .to_owned();
                    show_toast(&ui, &rt, &format!("CSV siap dibuka di Excel: {name}"), 0);
                }
                Err(_) => {
                    show_toast(&ui, &rt, "Gagal mengekspor laporan CSV.", 2);
                }
            }
        });
    }

    // Refresh Backup List
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_refresh_backups(move || {
            let Some(ui) = weak.upgrade() else { return };
            refresh_ui(&ui, &rt.borrow());
            show_toast(&ui, &rt, "Daftar cadangan diperbarui.", 3);
        });
    }

    // Tantangan Celengan Seru
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_select_challenge_mode(move |mode| {
            let Some(ui) = weak.upgrade() else { return };
            let m = mode.clamp(0, 2) as u8;
            {
                let mut state = rt.borrow_mut();
                let snapshot = state.store.data.clone();
                set_or_reset_challenge(&mut state.store.data, m, false);
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    return;
                }
            }
            refresh_ui(&ui, &rt.borrow());
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_stamp_challenge(move || {
            let Some(ui) = weak.upgrade() else { return };
            let res = {
                let mut state = rt.borrow_mut();
                let Some(goal_id) = active_goal_id_at_index(&state.store.data, 0) else {
                    drop(state);
                    show_toast(&ui, &rt, "Buat minimal 1 target aktif dulu ya.", 2);
                    return;
                };
                let wallet = state.store.data.default_wallet;
                let snapshot = state.store.data.clone();
                match stamp_challenge(&mut state.store.data, goal_id, wallet, now_seconds()) {
                    Ok(ok) => {
                        if state.store.save().is_err() {
                            state.store.data = snapshot;
                            drop(state);
                            show_toast(&ui, &rt, "Gagal menyimpan progres tantangan.", 2);
                            return;
                        }
                        ok
                    }
                    Err(err) => {
                        state.store.data = snapshot;
                        drop(state);
                        show_toast(&ui, &rt, err, 2);
                        return;
                    }
                }
            };
            let (outcome, amount, challenge_finished) = res;
            refresh_ui(&ui, &rt.borrow());
            show_deposit_outcome_toast(&ui, &rt, &outcome, amount);
            if challenge_finished {
                trigger_celebration(&ui, &rt);
                show_toast(&ui, &rt, "Tantangan Celengan selesai 100%! 🏆✨", 1);
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_reset_challenge(move || {
            let Some(ui) = weak.upgrade() else { return };
            {
                let mut state = rt.borrow_mut();
                let mode = state.store.data.challenge.mode;
                let snapshot = state.store.data.clone();
                set_or_reset_challenge(&mut state.store.data, mode, true);
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    return;
                }
            }
            refresh_ui(&ui, &rt.borrow());
            show_toast(&ui, &rt, "Tantangan diulang dari Langkah #1 🌱", 3);
        });
    }

    // Cross-Device Import & Export Hub
    {
        let weak = ui.as_weak();
        ui.on_open_import_export_dialog(move || {
            let Some(ui) = weak.upgrade() else { return };
            ui.set_import_pin("".into());
            ui.set_import_needs_pin(false);
            ui.set_import_status_text("".into());
            ui.set_import_status_is_error(false);
            ui.set_show_import_export_dialog(true);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let export_doc = platform.export_doc.clone();
        ui.on_export_json_document(move || {
            let Some(ui) = weak.upgrade() else { return };
            let state = rt.borrow();
            match state.store.export_payload_string() {
                Ok(payload) => {
                    if let Some(ref handler) = export_doc {
                        let name = format!("saku-backup-{}.json", now_seconds());
                        drop(state);
                        handler(&name, "application/json", &payload);
                    } else {
                        match state.store.export_backup(&state.export_dir) {
                            Ok(saved) => {
                                let name = saved
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("backup.json")
                                    .to_owned();
                                drop(state);
                                refresh_ui(&ui, &rt.borrow());
                                ui.set_import_status_is_error(false);
                                ui.set_import_status_text(
                                    format!("Cadangan JSON tersimpan: {name}").into(),
                                );
                            }
                            Err(_) => {
                                ui.set_import_status_is_error(true);
                                ui.set_import_status_text(
                                    "Gagal menulis file JSON cadangan.".into(),
                                );
                            }
                        }
                    }
                }
                Err(msg) => {
                    ui.set_import_status_is_error(true);
                    ui.set_import_status_text(msg.into());
                }
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let export_doc = platform.export_doc.clone();
        ui.on_export_csv_document(move || {
            let Some(ui) = weak.upgrade() else { return };
            let state = rt.borrow();
            match state.store.export_csv_string() {
                Ok(csv) => {
                    if let Some(ref handler) = export_doc {
                        let name = format!("saku-riwayat-{}.csv", now_seconds());
                        drop(state);
                        handler(&name, "text/csv", &csv);
                    } else {
                        match state.store.export_csv(&state.export_dir) {
                            Ok(saved) => {
                                let name = saved
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("transaksi.csv")
                                    .to_owned();
                                ui.set_import_status_is_error(false);
                                ui.set_import_status_text(
                                    format!("Laporan CSV tersimpan: {name}").into(),
                                );
                            }
                            Err(_) => {
                                ui.set_import_status_is_error(true);
                                ui.set_import_status_text("Gagal menulis file CSV.".into());
                            }
                        }
                    }
                }
                Err(msg) => {
                    ui.set_import_status_is_error(true);
                    ui.set_import_status_text(msg.into());
                }
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let share_text = platform.share_text;
        let copy_clip = platform.copy_clipboard;
        ui.on_share_or_copy_backup(move || {
            let Some(ui) = weak.upgrade() else { return };
            let payload_res = rt.borrow().store.export_payload_string();
            match payload_res {
                Ok(payload) => {
                    if let Some(ref copier) = copy_clip {
                        copier(&payload);
                    }
                    if let Some(ref sharer) = share_text {
                        sharer("Cadangan Tabungan Saku", &payload);
                        ui.set_import_status_is_error(false);
                        ui.set_import_status_text(
                            "Kode cadangan disalin & siap dikirim lewat Share.".into(),
                        );
                    } else {
                        #[cfg(not(target_os = "android"))]
                        {
                            if desktop_copy_clipboard(&payload) {
                                ui.set_import_status_is_error(false);
                                ui.set_import_status_text(
                                    "Kode JSON cadangan berhasil disalin ke papan klip.".into(),
                                );
                            } else {
                                ui.set_import_status_is_error(true);
                                ui.set_import_status_text(
                                    "Gagal menyalin ke papan klip Windows.".into(),
                                );
                            }
                        }
                    }
                }
                Err(msg) => {
                    ui.set_import_status_is_error(true);
                    ui.set_import_status_text(msg.into());
                }
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let pick_doc = platform.pick_import_doc;
        ui.on_pick_import_file(move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Some(ref picker) = pick_doc {
                picker();
            } else {
                let backups = Store::list_backups(&rt.borrow().export_dir);
                if let Some(latest) = backups.first() {
                    let path = rt.borrow().export_dir.join(&latest.filename);
                    match std::fs::read_to_string(&path) {
                        Ok(raw) => {
                            ui.set_import_text(raw.into());
                            ui.set_import_status_is_error(false);
                            ui.set_import_status_text(
                                format!(
                                    "Memuat {} — ketuk \"Pulihkan Data\" untuk mengimpor.",
                                    latest.filename
                                )
                                .into(),
                            );
                        }
                        Err(_) => {
                            ui.set_import_status_is_error(true);
                            ui.set_import_status_text("Gagal membaca file cadangan lokal.".into());
                        }
                    }
                } else {
                    ui.set_import_status_is_error(true);
                    ui.set_import_status_text(
                        "Belum ada file cadangan di folder Saku Backups. Tempel teks JSON langsung saja."
                            .into(),
                    );
                }
            }
        });
    }

    {
        #[cfg(not(target_os = "android"))]
        let weak = ui.as_weak();
        let req_clip = platform.request_clipboard;
        ui.on_paste_import_clipboard(move || {
            if let Some(ref requester) = req_clip {
                requester();
            } else {
                #[cfg(not(target_os = "android"))]
                if let Some(ui) = weak.upgrade() {
                    match desktop_read_clipboard() {
                        Some(text) => {
                            ui.set_import_text(text.into());
                            ui.set_import_status_is_error(false);
                            ui.set_import_status_text(
                                "Teks ditempel. Ketuk \"Pulihkan Data\" untuk melanjutkan.".into(),
                            );
                        }
                        None => {
                            ui.set_import_status_is_error(true);
                            ui.set_import_status_text("Papan klip masih kosong.".into());
                        }
                    }
                }
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_submit_import_payload(move || {
            let Some(ui) = weak.upgrade() else { return };
            handle_import_submit(&ui, &rt);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_android_import_received(move |raw_json| {
            let Some(ui) = weak.upgrade() else { return };
            let json = raw_json.to_string();
            if ui.get_is_locked() {
                rt.borrow_mut().pending_import_json = Some(json);
                show_toast(&ui, &rt, "Buka kunci PIN dulu untuk melanjutkan impor.", 2);
                return;
            }
            ui.set_import_text(json.into());
            ui.set_import_pin("".into());
            ui.set_import_needs_pin(false);
            ui.set_import_status_text("".into());
            ui.set_import_status_is_error(false);
            ui.set_show_import_export_dialog(true);
            handle_import_submit(&ui, &rt);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_android_document_status(move |ok, msg| {
            let Some(ui) = weak.upgrade() else { return };
            let msg_str = msg.to_string();
            ui.set_import_status_is_error(!ok);
            ui.set_import_status_text(msg_str.clone().into());
            show_toast(&ui, &rt, &msg_str, if ok { 0 } else { 2 });
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_android_clipboard_received(move |text| {
            let Some(ui) = weak.upgrade() else { return };
            let trimmed = text.trim();
            if trimmed.is_empty() {
                ui.set_import_status_is_error(true);
                ui.set_import_status_text("Papan klip kosong atau bukan teks.".into());
                return;
            }
            ui.set_import_text(trimmed.into());
            ui.set_import_status_is_error(false);
            ui.set_import_status_text(
                "Cadangan ditempel. Ketuk \"Pulihkan Data\" untuk melanjutkan.".into(),
            );
            show_toast(&ui, &rt, "Teks cadangan berhasil ditempel ✨", 3);
        });
    }

    // Auto-Deteksi Transaksi Bank & E-Wallet
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let fetch_ad = platform.fetch_autodetect_json.clone();
        let refresh_ad = platform.refresh_autodetect.clone();
        ui.on_open_autodetect_dialog(move || {
            let Some(ui) = weak.upgrade() else { return };
            if fetch_ad.is_some() {
                sync_autodetect_from_platform(&ui, &rt, &fetch_ad);
            } else if let Some(ref refresher) = refresh_ad {
                refresher();
            }
            ui.set_show_autodetect_dialog(true);
        });
    }

    {
        let weak = ui.as_weak();
        let rt = Rc::clone(&runtime);
        let open_perm = platform.open_notif_settings;
        ui.on_autodetect_open_permission(move || {
            if let Some(ref handler) = open_perm {
                handler();
            } else if let Some(ui) = weak.upgrade() {
                show_toast(
                    &ui,
                    &rt,
                    "Akses notifikasi hanya tersedia pada perangkat Android.",
                    3,
                );
            }
        });
    }

    {
        let open_info = platform.open_app_info;
        ui.on_autodetect_open_app_info(move || {
            if let Some(ref handler) = open_info {
                handler();
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let set_master = platform.set_autodetect_master;
        let fetch_ad = platform.fetch_autodetect_json.clone();
        ui.on_autodetect_toggle_master(move || {
            let Some(ui) = weak.upgrade() else { return };
            let next = !rt.borrow().autodetect_master;
            rt.borrow_mut().autodetect_master = next;
            if let Some(ref handler) = set_master {
                handler(next);
                sync_autodetect_from_platform(&ui, &rt, &fetch_ad);
            } else {
                apply_autodetect_ui(&ui, &rt.borrow());
            }
            show_toast(
                &ui,
                &rt,
                if next {
                    "Pemantauan notifikasi bank aktif 🔔"
                } else {
                    "Pemantauan notifikasi dijeda"
                },
                3,
            );
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let toggle_app = platform.toggle_bank_app;
        let fetch_ad = platform.fetch_autodetect_json.clone();
        ui.on_autodetect_toggle_app(move |pkg| {
            let Some(ui) = weak.upgrade() else { return };
            let pkg_str = pkg.to_string();
            {
                let mut state = rt.borrow_mut();
                if let Some(app) = state
                    .installed_bank_apps
                    .iter_mut()
                    .find(|a| a.pkg == pkg_str)
                {
                    app.checked = !app.checked;
                }
            }
            if let Some(ref handler) = toggle_app {
                handler(&pkg_str);
                sync_autodetect_from_platform(&ui, &rt, &fetch_ad);
            } else {
                apply_autodetect_ui(&ui, &rt.borrow());
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let set_all = platform.set_all_bank_apps;
        let fetch_ad = platform.fetch_autodetect_json.clone();
        ui.on_autodetect_set_all_apps(move |enabled| {
            let Some(ui) = weak.upgrade() else { return };
            for app in &mut rt.borrow_mut().installed_bank_apps {
                app.checked = enabled;
            }
            if let Some(ref handler) = set_all {
                handler(enabled);
                sync_autodetect_from_platform(&ui, &rt, &fetch_ad);
            } else {
                apply_autodetect_ui(&ui, &rt.borrow());
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let fetch_ad = platform.fetch_autodetect_json.clone();
        let refresh_ad = platform.refresh_autodetect.clone();
        ui.on_autodetect_refresh(move || {
            let Some(ui) = weak.upgrade() else { return };
            if fetch_ad.is_some() {
                sync_autodetect_from_platform(&ui, &rt, &fetch_ad);
            } else if let Some(ref refresher) = refresh_ad {
                refresher();
            } else {
                apply_autodetect_ui(&ui, &rt.borrow());
            }
            show_toast(&ui, &rt, "Daftar aplikasi bank diperbarui 🔄", 3);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let simulate_tx = platform.simulate_detected_tx;
        let fetch_ad = platform.fetch_autodetect_json.clone();
        ui.on_autodetect_simulate(move || {
            let Some(ui) = weak.upgrade() else { return };
            if let Some(ref sim) = simulate_tx {
                sim();
                sync_autodetect_from_platform(&ui, &rt, &fetch_ad);
            } else {
                let mut state = rt.borrow_mut();
                let (app_name, wallet) = state
                    .installed_bank_apps
                    .iter()
                    .find(|a| a.checked)
                    .map(|a| (a.name.clone(), WalletKind::from_index(a.wallet_index)))
                    .unwrap_or_else(|| ("myBCA".into(), WalletKind::Bank));
                let sim_id = format!("sim-{}", now_seconds());
                let dst_name = if app_name == "DANA" { "myBCA" } else { "DANA" };
                state.detected_txs.insert(
                    0,
                    ParsedBankTx {
                        id: sim_id,
                        app_name: app_name.clone(),
                        target_app: dst_name.to_owned(),
                        wallet,
                        amount: 600_000,
                        is_incoming: false,
                        is_transfer: true,
                        summary: format!("Top up {dst_name} Rp 600.000 dari {app_name} berhasil."),
                        ts_secs: now_seconds(),
                    },
                );
                state.detected_txs.truncate(15);
                apply_autodetect_ui(&ui, &state);
            }
            ui.set_show_autodetect_dialog(false);
            ui.set_active_tab(0);
            show_toast(
                &ui,
                &rt,
                "Contoh transaksi muncul di Beranda & Notifikasi ✨",
                0,
            );
        });
    }

    {
        let weak = ui.as_weak();
        let rt = Rc::clone(&runtime);
        let req_post = platform.request_post_notif;
        ui.on_autodetect_request_post_notif(move || {
            if let Some(ref handler) = req_post {
                handler();
            } else if let Some(ui) = weak.upgrade() {
                show_toast(
                    &ui,
                    &rt,
                    "Izin pop-up notifikasi hanya diperlukan di Android 13+.",
                    3,
                );
            }
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_android_autodetect_state(move |snapshot_json| {
            let Some(ui) = weak.upgrade() else { return };
            ingest_autodetect_snapshot_json(&ui, &rt, &snapshot_json);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let dismiss_tx_android = platform.dismiss_detected_tx.clone();
        ui.on_confirm_detected_deposit(move |tx_id| {
            let Some(ui) = weak.upgrade() else { return };
            let id_str = tx_id.to_string();
            let outcome_pair = {
                let mut state = rt.borrow_mut();
                let Some(tx) = state.detected_txs.iter().find(|t| t.id == id_str).cloned() else {
                    return;
                };
                let Some(goal_id) = active_goal_id_at_index(&state.store.data, 0) else {
                    drop(state);
                    show_toast(&ui, &rt, "Buat target tabungan aktif dulu ya.", 2);
                    return;
                };
                let note: String = format!("{} · {}", tx.route_label(), tx.summary)
                    .chars()
                    .take(48)
                    .collect();
                let snapshot = state.store.data.clone();
                let res = match record_deposit(
                    &mut state.store.data,
                    goal_id,
                    tx.amount,
                    &note,
                    tx.wallet,
                    now_seconds(),
                ) {
                    Ok(out) => out,
                    Err(err) => {
                        state.store.data = snapshot;
                        drop(state);
                        show_toast(&ui, &rt, err, 2);
                        return;
                    }
                };
                if state.store.save().is_err() {
                    state.store.data = snapshot;
                    drop(state);
                    show_toast(&ui, &rt, "Gagal menyimpan setoran terdeteksi.", 2);
                    return;
                }
                state.detected_txs.retain(|t| t.id != id_str);
                (res, tx.amount)
            };
            if let Some(ref dismisser) = dismiss_tx_android {
                dismisser(&id_str);
            }
            refresh_ui(&ui, &rt.borrow());
            show_deposit_outcome_toast(&ui, &rt, &outcome_pair.0, outcome_pair.1);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_review_detected_tx(move |tx_id, as_deposit| {
            let Some(ui) = weak.upgrade() else { return };
            let id_str = tx_id.to_string();
            let (tx_opt, has_goals) = {
                let mut state = rt.borrow_mut();
                let has_goals = !ordered_active_goals(&state.store.data).is_empty();
                let found = state.detected_txs.iter().find(|t| t.id == id_str).cloned();
                if found.is_some() {
                    state.reviewing_detected_tx_id = Some(id_str);
                }
                (found, has_goals)
            };
            let Some(tx) = tx_opt else { return };
            if !tx.is_transfer && !tx.is_incoming {
                open_detected_expense_dialog(&ui, &rt, &tx);
                return;
            }
            if !has_goals {
                rt.borrow_mut().reviewing_detected_tx_id = None;
                show_toast(&ui, &rt, "Buat target aktif terlebih dahulu.", 2);
                return;
            }
            let state = rt.borrow();
            prefill_detected_deposit_or_withdraw(&ui, &state.store.data, &tx, as_deposit);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_open_detected_tx(move |tx_id| {
            let Some(ui) = weak.upgrade() else { return };
            let id_str = tx_id.to_string();
            open_detected_tx_modal(&ui, &rt, &id_str);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let dismiss_tx_android = platform.dismiss_detected_tx.clone();
        ui.on_dismiss_detected_tx(move |tx_id| {
            let Some(ui) = weak.upgrade() else { return };
            let id_str = tx_id.to_string();
            rt.borrow_mut().detected_txs.retain(|t| t.id != id_str);
            if let Some(ref dismisser) = dismiss_tx_android {
                dismisser(&id_str);
            }
            apply_autodetect_ui(&ui, &rt.borrow());
            show_toast(&ui, &rt, "Notifikasi diabaikan.", 3);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        let clear_all_android = platform.clear_all_detected_txs;
        ui.on_clear_all_detected_txs(move || {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().detected_txs.clear();
            if let Some(ref clearer) = clear_all_android {
                clearer();
            }
            apply_autodetect_ui(&ui, &rt.borrow());
            show_toast(&ui, &rt, "Semua riwayat deteksi dibersihkan.", 3);
        });
    }

    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(40), move || {
        if let Some(ui) = weak.upgrade() {
            ui.set_startup_progress(1.0);
        }
    });

    #[cfg(not(target_os = "android"))]
    if !ui.get_is_locked() {
        if let Ok(tab_str) = std::env::var("SAKU_PREVIEW_TAB")
            && let Ok(tab) = tab_str.parse::<i32>()
        {
            ui.set_active_tab(tab.clamp(0, 3));
        }
        if let Ok(sub_str) = std::env::var("SAKU_PREVIEW_SUBTAB")
            && let Ok(sub) = sub_str.parse::<i32>()
        {
            let sub = sub.clamp(0, 2);
            if ui.get_active_tab() == 1 {
                ui.set_goal_subtab(sub);
            } else if ui.get_active_tab() == 2 {
                ui.set_history_subtab(sub);
            }
        }
        if let Ok(modal) = std::env::var("SAKU_PREVIEW_MODAL") {
            match modal.as_str() {
                "quick" => ui.invoke_open_quick_action(),
                "save" => ui.invoke_open_save_dialog(0),
                "transfer" => ui.invoke_open_transfer_dialog(),
                "goal" => ui.invoke_open_create_goal_dialog(),
                "import" => ui.invoke_open_import_export_dialog(),
                "portal" => {
                    ui.set_portal_bg(slint::Color::from_rgb_u8(0x16, 0x1c, 0x17));
                    ui.set_portal_ring(slint::Color::from_rgb_u8(0x9c, 0xc9, 0x7f));
                    ui.set_portal_to_dark(true);
                    ui.set_portal_expand(0.28);
                    ui.set_portal_opacity(1.0);
                    ui.set_portal_active(true);
                }
                "autodetect" => ui.invoke_open_autodetect_dialog(),
                "detected_tx" => {
                    rt_preview_detected(&ui, &runtime);
                }
                _ => {}
            }
        }
    }

    ui.run()?;
    Ok(())
}

#[cfg(not(target_os = "android"))]
fn rt_preview_detected(ui: &MainWindow, runtime: &Rc<RefCell<AppRuntime>>) {
    {
        let mut state = runtime.borrow_mut();
        state.detected_txs = vec![
            ParsedBankTx {
                id: "preview-1".into(),
                app_name: "myBCA".into(),
                target_app: "DANA".into(),
                wallet: WalletKind::Bank,
                amount: 600_000,
                is_incoming: false,
                is_transfer: true,
                summary: "Top up DANA Rp 600.000 dari myBCA berhasil.".into(),
                ts_secs: now_seconds(),
            },
            ParsedBankTx {
                id: "preview-2".into(),
                app_name: "Bank Jago".into(),
                target_app: String::new(),
                wallet: WalletKind::Bank,
                amount: 250_000,
                is_incoming: true,
                is_transfer: false,
                summary: "Transfer masuk Rp 250.000 berhasil diterima.".into(),
                ts_secs: now_seconds().saturating_sub(120),
            },
        ];
    }
    apply_autodetect_ui(ui, &runtime.borrow());
}

#[cfg(not(target_os = "android"))]
pub fn run_desktop() {
    if let Err(error) = run_app(
        storage_path(),
        backup_dir(),
        None,
        None,
        PlatformOps::default(),
    ) {
        eprintln!("Saku gagal dibuka: {error}");
    }
}

#[cfg(target_os = "android")]
fn call_android_activity_void(
    app: &slint::android::AndroidApp,
    method_name: &jni::strings::JNIStr,
) {
    use jni::objects::JObject;
    use jni::{JavaVM, jni_sig};

    let Ok(jvm) = JavaVM::singleton() else {
        return;
    };
    let _ = jvm.attach_current_thread(|env| -> jni::errors::Result<()> {
        let activity_ptr = app.activity_as_ptr().cast();
        // SAFETY: `activity_as_ptr()` is AndroidApp's global jobject for SakuActivity.
        let activity = unsafe { env.as_cast_raw::<jni::refs::Global<JObject>>(&activity_ptr)? };
        let _ = env.call_method(activity.as_ref(), method_name, jni_sig!("()V"), &[]);
        if env.exception_check() {
            env.exception_clear();
        }
        Ok(())
    });
}

#[cfg(target_os = "android")]
fn call_android_activity_str1(
    app: &slint::android::AndroidApp,
    method_name: &jni::strings::JNIStr,
    arg1: &str,
) {
    use jni::objects::{JObject, JValue};
    use jni::{JavaVM, jni_sig};

    let Ok(jvm) = JavaVM::singleton() else {
        return;
    };
    let _ = jvm.attach_current_thread(|env| -> jni::errors::Result<()> {
        let activity_ptr = app.activity_as_ptr().cast();
        let activity = unsafe { env.as_cast_raw::<jni::refs::Global<JObject>>(&activity_ptr)? };
        let j1 = env.new_string(arg1)?;
        let _ = env.call_method(
            activity.as_ref(),
            method_name,
            jni_sig!("(Ljava/lang/String;)V"),
            &[JValue::Object(j1.as_ref())],
        );
        if env.exception_check() {
            env.exception_clear();
        }
        Ok(())
    });
}

#[cfg(target_os = "android")]
fn call_android_activity_ret_string(
    app: &slint::android::AndroidApp,
    method_name: &jni::strings::JNIStr,
) -> Option<String> {
    use jni::objects::{JObject, JString};
    use jni::{JavaVM, jni_sig};

    let jvm = JavaVM::singleton().ok()?;
    let res = jvm.attach_current_thread(|env| -> jni::errors::Result<String> {
        let activity_ptr = app.activity_as_ptr().cast();
        // SAFETY: `activity_as_ptr()` is AndroidApp's global jobject for SakuActivity.
        let activity = unsafe { env.as_cast_raw::<jni::refs::Global<JObject>>(&activity_ptr)? };
        let val = env.call_method(
            activity.as_ref(),
            method_name,
            jni_sig!("()Ljava/lang/String;"),
            &[],
        );
        if env.exception_check() {
            env.exception_clear();
            return Ok(String::new());
        }
        let obj = val?.l()?;
        if obj.is_null() {
            return Ok(String::new());
        }
        let jstr: JString<'_> = env.cast_local::<JString>(obj)?;
        jstr.try_to_string(env)
    });
    match res {
        Ok(s) if !s.is_empty() => Some(s),
        _ => None,
    }
}

#[cfg(target_os = "android")]
fn call_android_activity_str2(
    app: &slint::android::AndroidApp,
    method_name: &jni::strings::JNIStr,
    arg1: &str,
    arg2: &str,
) {
    use jni::objects::{JObject, JValue};
    use jni::{JavaVM, jni_sig};

    let Ok(jvm) = JavaVM::singleton() else {
        return;
    };
    let _ = jvm.attach_current_thread(|env| -> jni::errors::Result<()> {
        let activity_ptr = app.activity_as_ptr().cast();
        let activity = unsafe { env.as_cast_raw::<jni::refs::Global<JObject>>(&activity_ptr)? };
        let j1 = env.new_string(arg1)?;
        let j2 = env.new_string(arg2)?;
        let _ = env.call_method(
            activity.as_ref(),
            method_name,
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
            &[JValue::Object(j1.as_ref()), JValue::Object(j2.as_ref())],
        );
        if env.exception_check() {
            env.exception_clear();
        }
        Ok(())
    });
}

#[cfg(target_os = "android")]
fn call_android_activity_str3(
    app: &slint::android::AndroidApp,
    method_name: &jni::strings::JNIStr,
    arg1: &str,
    arg2: &str,
    arg3: &str,
) {
    use jni::objects::{JObject, JValue};
    use jni::{JavaVM, jni_sig};

    let Ok(jvm) = JavaVM::singleton() else {
        return;
    };
    let _ = jvm.attach_current_thread(|env| -> jni::errors::Result<()> {
        let activity_ptr = app.activity_as_ptr().cast();
        let activity = unsafe { env.as_cast_raw::<jni::refs::Global<JObject>>(&activity_ptr)? };
        let j1 = env.new_string(arg1)?;
        let j2 = env.new_string(arg2)?;
        let j3 = env.new_string(arg3)?;
        let _ = env.call_method(
            activity.as_ref(),
            method_name,
            jni_sig!("(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
            &[
                JValue::Object(j1.as_ref()),
                JValue::Object(j2.as_ref()),
                JValue::Object(j3.as_ref()),
            ],
        );
        if env.exception_check() {
            env.exception_clear();
        }
        Ok(())
    });
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_saku_simpel_SakuActivity_nativeOnKeyboardHidden<'local>(
    _env: jni::EnvUnowned<'local>,
    _cls: jni::objects::JClass<'local>,
) {
    if let Ok(guard) = ANDROID_UI.lock()
        && let Some(weak) = guard.as_ref()
    {
        let _ = weak.upgrade_in_event_loop(|ui| {
            ui.invoke_system_keyboard_hidden();
        });
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_saku_simpel_SakuActivity_nativeOnImportJson<'local>(
    mut env: jni::EnvUnowned<'local>,
    _cls: jni::objects::JClass<'local>,
    json: jni::objects::JString<'local>,
) {
    let text = env
        .with_env(|env| -> jni::errors::Result<String> {
            if json.is_null() {
                Ok(String::new())
            } else {
                json.try_to_string(env)
            }
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    if !text.is_empty()
        && let Ok(guard) = ANDROID_UI.lock()
        && let Some(weak) = guard.as_ref()
    {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.invoke_android_import_received(text.into());
        });
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_saku_simpel_SakuActivity_nativeOnDocumentStatus<'local>(
    mut env: jni::EnvUnowned<'local>,
    _cls: jni::objects::JClass<'local>,
    success: jni::sys::jboolean,
    message: jni::objects::JString<'local>,
) {
    let text = env
        .with_env(|env| -> jni::errors::Result<String> {
            if message.is_null() {
                Ok(String::new())
            } else {
                message.try_to_string(env)
            }
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    let ok = success;
    if let Ok(guard) = ANDROID_UI.lock()
        && let Some(weak) = guard.as_ref()
    {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.invoke_android_document_status(ok, text.into());
        });
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_saku_simpel_SakuActivity_nativeOnClipboardText<'local>(
    mut env: jni::EnvUnowned<'local>,
    _cls: jni::objects::JClass<'local>,
    text: jni::objects::JString<'local>,
) {
    let clip = env
        .with_env(|env| -> jni::errors::Result<String> {
            if text.is_null() {
                Ok(String::new())
            } else {
                text.try_to_string(env)
            }
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    if let Ok(guard) = ANDROID_UI.lock()
        && let Some(weak) = guard.as_ref()
    {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.invoke_android_clipboard_received(clip.into());
        });
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_saku_simpel_SakuActivity_nativeOnAutoDetectState<'local>(
    mut env: jni::EnvUnowned<'local>,
    _cls: jni::objects::JClass<'local>,
    snapshot_json: jni::objects::JString<'local>,
) {
    let json = env
        .with_env(|env| -> jni::errors::Result<String> {
            if snapshot_json.is_null() {
                Ok(String::new())
            } else {
                snapshot_json.try_to_string(env)
            }
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    if !json.is_empty()
        && let Ok(guard) = ANDROID_UI.lock()
        && let Some(weak) = guard.as_ref()
    {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.invoke_android_autodetect_state(json.into());
        });
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_saku_simpel_SakuActivity_nativeOnWalletImageSelected<'local>(
    mut env: jni::EnvUnowned<'local>,
    _cls: jni::objects::JClass<'local>,
    wallet_id: jni::objects::JString<'local>,
    path: jni::objects::JString<'local>,
) {
    let values = env
        .with_env(|env| -> jni::errors::Result<(String, String)> {
            Ok((wallet_id.try_to_string(env)?, path.try_to_string(env)?))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    if let Ok(guard) = ANDROID_UI.lock()
        && let Some(weak) = guard.as_ref()
    {
        let wallet_id = values.0;
        let path = values.1;
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.invoke_android_wallet_image_selected(wallet_id.into(), path.into());
        });
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_saku_simpel_SakuActivity_nativeOnReceiptImageSelected<'local>(
    mut env: jni::EnvUnowned<'local>,
    _cls: jni::objects::JClass<'local>,
    path: jni::objects::JString<'local>,
    preview_path: jni::objects::JString<'local>,
) {
    let paths = env
        .with_env(|env| -> jni::errors::Result<(String, String)> {
            Ok((path.try_to_string(env)?, preview_path.try_to_string(env)?))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    if let Ok(guard) = ANDROID_UI.lock()
        && let Some(weak) = guard.as_ref()
    {
        let path = paths.0;
        let preview_path = paths.1;
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.invoke_android_receipt_image_selected(path.into(), preview_path.into());
        });
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_saku_simpel_SakuActivity_nativeOnGiphySearchResults<'local>(
    mut env: jni::EnvUnowned<'local>,
    _cls: jni::objects::JClass<'local>,
    json: jni::objects::JString<'local>,
    status: jni::objects::JString<'local>,
) {
    let values = env
        .with_env(|env| -> jni::errors::Result<(String, String)> {
            Ok((json.try_to_string(env)?, status.try_to_string(env)?))
        })
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>();
    if let Ok(guard) = ANDROID_UI.lock()
        && let Some(weak) = guard.as_ref()
    {
        let json = values.0;
        let status = values.1;
        let _ = weak.upgrade_in_event_loop(move |ui| {
            ui.invoke_android_giphy_search_results(json.into(), status.into());
        });
    }
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    let bg_hook: BgHookSlot = Rc::new(RefCell::new(None));
    let hook_listener = Rc::clone(&bg_hook);
    let touch_hook: BgHookSlot = Rc::new(RefCell::new(None));
    let touch_listener = Rc::clone(&touch_hook);
    if let Err(error) = slint::android::init_with_event_listener(app.clone(), move |event| {
        use slint::android::android_activity::{MainEvent, PollEvent};
        match event {
            PollEvent::Main(MainEvent::Pause | MainEvent::Stop) => {
                if let Some(cb) = hook_listener.borrow().as_ref() {
                    cb();
                }
            }
            PollEvent::Main(MainEvent::InputAvailable) => {
                if let Some(cb) = touch_listener.borrow().as_ref() {
                    cb();
                }
            }
            _ => {}
        }
    }) {
        eprintln!("Gagal menyiapkan tampilan Android: {error}");
        return;
    }
    let Some(data_dir) = app.internal_data_path() else {
        eprintln!("Direktori data privat Android tidak tersedia.");
        return;
    };
    let data_path = data_dir.join("savings.json");
    let export_dir = data_dir.join("backups");
    let app_show_kbd = app.clone();
    let app_hide_kbd = app.clone();
    let app_export = app.clone();
    let app_pick = app.clone();
    let app_share = app.clone();
    let app_copy = app.clone();
    let app_paste = app.clone();
    let app_ad_fetch = app.clone();
    let app_ad_refresh = app.clone();
    let app_ad_perm = app.clone();
    let app_ad_info = app.clone();
    let app_ad_master = app.clone();
    let app_ad_toggle = app.clone();
    let app_ad_all = app.clone();
    let app_ad_dismiss = app.clone();
    let app_ad_clear_all = app.clone();
    let app_ad_post_notif = app.clone();
    let app_ad_ack_open = app.clone();
    let app_ad_sim = app.clone();
    let app_wallet_image = app.clone();
    let app_pick_receipt = app.clone();
    let app_search_giphy = app.clone();
    let app_get_giphy_key = app.clone();
    let app_save_giphy_key = app.clone();
    let platform = PlatformOps {
        show_kbd: Some(Box::new(move || {
            call_android_activity_void(&app_show_kbd, jni::jni_str!("requestShowKeyboard"))
        })),
        hide_kbd: Some(Box::new(move || {
            call_android_activity_void(&app_hide_kbd, jni::jni_str!("requestHideKeyboard"))
        })),
        export_doc: Some(Rc::new(move |name, mime, content| {
            call_android_activity_str3(
                &app_export,
                jni::jni_str!("exportDocument"),
                name,
                mime,
                content,
            )
        })),
        pick_import_doc: Some(Box::new(move || {
            call_android_activity_void(&app_pick, jni::jni_str!("pickImportDocument"))
        })),
        share_text: Some(Box::new(move |title, content| {
            call_android_activity_str2(&app_share, jni::jni_str!("shareText"), title, content)
        })),
        copy_clipboard: Some(Box::new(move |content| {
            call_android_activity_str1(&app_copy, jni::jni_str!("copyToClipboard"), content)
        })),
        request_clipboard: Some(Box::new(move || {
            call_android_activity_void(&app_paste, jni::jni_str!("requestClipboardPaste"))
        })),
        fetch_autodetect_json: Some(Rc::new(move || {
            call_android_activity_ret_string(
                &app_ad_fetch,
                jni::jni_str!("getAutoDetectSnapshotJson"),
            )
        })),
        refresh_autodetect: Some(Rc::new(move || {
            call_android_activity_void(&app_ad_refresh, jni::jni_str!("refreshAutoDetectState"))
        })),
        open_notif_settings: Some(Box::new(move || {
            call_android_activity_void(
                &app_ad_perm,
                jni::jni_str!("openNotificationAccessSettings"),
            )
        })),
        open_app_info: Some(Box::new(move || {
            call_android_activity_void(&app_ad_info, jni::jni_str!("openAppDetailsSettings"))
        })),
        set_autodetect_master: Some(Box::new(move |en| {
            call_android_activity_str1(
                &app_ad_master,
                jni::jni_str!("setAutoDetectMaster"),
                if en { "1" } else { "0" },
            )
        })),
        toggle_bank_app: Some(Box::new(move |pkg| {
            call_android_activity_str1(&app_ad_toggle, jni::jni_str!("toggleBankApp"), pkg)
        })),
        set_all_bank_apps: Some(Box::new(move |all| {
            call_android_activity_str1(
                &app_ad_all,
                jni::jni_str!("setAllBankApps"),
                if all { "all" } else { "none" },
            )
        })),
        dismiss_detected_tx: Some(Rc::new(move |tx_id| {
            call_android_activity_str1(&app_ad_dismiss, jni::jni_str!("dismissDetectedTx"), tx_id)
        })),
        clear_all_detected_txs: Some(Box::new(move || {
            call_android_activity_void(&app_ad_clear_all, jni::jni_str!("clearAllDetectedTxs"))
        })),
        request_post_notif: Some(Box::new(move || {
            call_android_activity_void(
                &app_ad_post_notif,
                jni::jni_str!("requestPostNotifPermission"),
            )
        })),
        ack_open_detected_tx: Some(Rc::new(move |tx_id| {
            call_android_activity_str1(&app_ad_ack_open, jni::jni_str!("ackOpenDetectedTx"), tx_id)
        })),
        simulate_detected_tx: Some(Box::new(move || {
            call_android_activity_void(&app_ad_sim, jni::jni_str!("simulateDetectedTx"))
        })),
        pick_wallet_image: Some(Rc::new(move |wallet_id| {
            call_android_activity_str1(
                &app_wallet_image,
                jni::jni_str!("pickWalletCardImage"),
                wallet_id,
            )
        })),
        pick_receipt_photo: Some(Rc::new(move |camera| {
            call_android_activity_str1(
                &app_pick_receipt,
                jni::jni_str!("pickReceiptPhoto"),
                if camera { "1" } else { "0" },
            )
        })),
        search_giphy: Some(Rc::new(move |query, key| {
            call_android_activity_str2(&app_search_giphy, jni::jni_str!("searchGiphy"), query, key)
        })),
        get_giphy_key: Some(Rc::new(move || {
            call_android_activity_ret_string(&app_get_giphy_key, jni::jni_str!("getGiphyApiKey"))
        })),
        save_giphy_key: Some(Rc::new(move |key| {
            call_android_activity_str1(&app_save_giphy_key, jni::jni_str!("saveGiphyApiKey"), key)
        })),
    };
    if let Err(error) = run_app(
        data_path,
        export_dir,
        Some(bg_hook),
        Some(touch_hook),
        platform,
    ) {
        eprintln!("Saku gagal dibuka: {error}");
    }
}
