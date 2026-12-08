pub mod model;
pub mod security;

use chrono::{Datelike, Local, TimeZone, Timelike};
use model::{
    EntryKind, Goal, RecurrenceFreq, RecurringPlan, SavingsData, Store, WalletKind, add_goal,
    add_recurring_plan, best_saving_streak, choice_from_deadline, compute_analytics,
    compute_badges, daily_mission_progress, date_time_label, delete_entry, delete_goal,
    delete_recurring_plan, due_recurring_plans, execute_recurring_plan, format_compact_rupiah,
    format_masked, format_rupiah, format_signed_rupiah, goal_pace_text, icon_to_index,
    index_to_icon, level_progress_percent, load_demo_data, mascot_next_text, mascot_speech_quote,
    mascot_stage_name, now_seconds, parse_rupiah_input, record_deposit, record_transfer,
    record_withdrawal, reset_all_data, saving_streak, savings_level, skip_recurring_plan,
    time_of_day_greeting, today_deposited, toggle_archive_goal, toggle_lock_goal, toggle_pin_goal,
    toggle_recurring_plan, resolve_distinct_index, update_goal, wallet_breakdown, weekly_breakdown,
};
use security::zeroize_string;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{cell::RefCell, path::PathBuf, rc::Rc};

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

struct AppRuntime {
    store: Store,
    export_dir: PathBuf,
    poke_count: u32,
    toast_seq: u64,
    mascot_seq: u64,
    hop_seq: u64,
    pending_confirm: PendingConfirm,
    selected_week_day: usize,
    goal_filter: i32,
    history_filter: i32,
    history_period: i32,
    history_search: String,
    deadline_modified: bool,
    pin_buffer: String,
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

    let from_idx = (ui.get_transfer_from_index().max(0) as usize).min(goals.len().saturating_sub(1));
    if let Some(from_goal) = goals.get(from_idx) {
        let saved = from_goal.saved;
        ui.set_transfer_from_locked(from_goal.locked);
        ui.set_transfer_25_str(((saved / 4).max(if saved > 0 { 1 } else { 0 })).to_string().into());
        ui.set_transfer_50_str(((saved / 2).max(if saved > 0 { 1 } else { 0 })).to_string().into());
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
        target_text: format!(
            "Target {}",
            format_masked(format_rupiah(goal.target), hide)
        )
        .into(),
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

fn build_activity_item(entry: &model::Entry, now_dt: chrono::DateTime<Local>, hide: bool) -> ActivityItem {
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
        EntryKind::Expense => format!("{time_str} · {} · {}", entry.goal_name, entry.wallet.label()),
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

fn entry_matches_period(created_at: u64, period: i32, now_dt: chrono::DateTime<Local>, now_secs: u64) -> bool {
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
        format!(
            "{}, {}!",
            time_of_day_greeting(now_dt.hour()),
            profile_name
        )
        .into(),
    );

    if rt.store.is_vault_locked() {
        ui.set_total_text("Rp ••••".into());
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
        ui.set_due_plans(ModelRc::new(VecModel::from(Vec::<RecurringPlanItem>::new())));
        ui.set_recurring_plans(ModelRc::new(VecModel::from(Vec::<RecurringPlanItem>::new())));
        ui.set_wallet_stats(ModelRc::new(VecModel::from(Vec::<WalletStatItem>::new())));
        ui.set_recent_activities(ModelRc::new(VecModel::from(Vec::<ActivityItem>::new())));
        ui.set_activities(ModelRc::new(VecModel::from(Vec::<ActivityItem>::new())));
        ui.set_backups(ModelRc::new(VecModel::from(Vec::<BackupItem>::new())));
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

    ui.set_monthly_net_text(
        format_masked(format_signed_rupiah(analytics.monthly_net), hide).into(),
    );
    ui.set_monthly_inflow_text(
        format_masked(format_rupiah(analytics.monthly_inflow), hide).into(),
    );
    ui.set_monthly_outflow_text(
        format_masked(format_rupiah(analytics.monthly_outflow), hide).into(),
    );
    ui.set_average_deposit_text(
        format_masked(format_rupiah(analytics.average_deposit), hide).into(),
    );
    ui.set_largest_deposit_text(
        format_masked(format_rupiah(analytics.largest_deposit), hide).into(),
    );
    ui.set_lifetime_saved_text(
        format_masked(format_rupiah(analytics.lifetime_saved), hide).into(),
    );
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
    let all_activities: Vec<ActivityItem> = data
        .entries
        .iter()
        .rev()
        .map(|e| build_activity_item(e, now_dt, hide))
        .collect();
    let recent_activities: Vec<ActivityItem> = all_activities.iter().take(4).cloned().collect();

    let search_lower = rt.history_search.trim().to_lowercase();
    let filtered_activities: Vec<ActivityItem> = data
        .entries
        .iter()
        .rev()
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
        .map(|e| build_activity_item(e, now_dt, hide))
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
    ui.set_has_activity(!data.entries.is_empty());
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

    sync_selected_goal_amounts(ui, data);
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
    ui.set_show_quick_sheet(false);
    ui.set_is_locked(true);
    ui.global::<Theme>().invoke_dismiss_soft_keyboard();
    sync_settings_drafts(ui, &state.store.data);
    refresh_ui(ui, &state);
}

#[cfg(target_os = "android")]
type BgHookSlot = Rc<RefCell<Option<Box<dyn Fn()>>>>;

#[cfg(not(target_os = "android"))]
type BgHookSlot = Rc<RefCell<Option<Box<dyn Fn()>>>>;

fn run_app(
    path: PathBuf,
    export_dir: PathBuf,
    on_background: Option<BgHookSlot>,
    on_request_keyboard: Option<Box<dyn Fn()>>,
    on_dismiss_keyboard: Option<Box<dyn Fn()>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let (store, recovered_from_corrupt) = Store::load(path);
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

    let today_idx = Local::now().weekday().num_days_from_monday() as usize;
    let runtime = Rc::new(RefCell::new(AppRuntime {
        store,
        export_dir: export_dir.clone(),
        poke_count: 0,
        toast_seq: 0,
        mascot_seq: 0,
        hop_seq: 0,
        pending_confirm: PendingConfirm::None,
        selected_week_day: today_idx,
        goal_filter: 0,
        history_filter: 0,
        history_period: 0,
        history_search: String::new(),
        deadline_modified: false,
        pin_buffer: String::new(),
    }));

    let ui = MainWindow::new()?;
    sync_settings_drafts(&ui, &runtime.borrow().store.data);
    refresh_ui(&ui, &runtime.borrow());
    ui.set_is_locked(initial_locked);
    ui.set_pin_lock_error(initial_lockout_err.into());

    if let Some(req_kbd) = on_request_keyboard {
        ui.global::<Theme>().on_request_soft_keyboard(move || {
            req_kbd();
        });
    }

    if let Some(hide_kbd) = on_dismiss_keyboard {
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
            let next_mood = {
                let mut state = rt.borrow_mut();
                state.poke_count = state.poke_count.saturating_add(1);
                let quote = mascot_speech_quote(&state.store.data, Local::now(), state.poke_count);
                ui.set_mascot_quote(quote.into());
                match state.poke_count % 3 {
                    1 => 2, // love
                    2 => 1, // excited
                    _ => 3, // cozy sleepy
                }
            };
            trigger_mascot_hop(&ui, &rt);
            trigger_mascot_mood(&ui, &rt, next_mood, 2_000);
        });
    }

    // Dark Mode
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_toggle_dark_mode(move || {
            let Some(ui) = weak.upgrade() else { return };
            let enabled = {
                let mut state = rt.borrow_mut();
                let prev = state.store.data.dark_mode;
                state.store.data.dark_mode = !prev;
                if state.store.save().is_err() {
                    state.store.data.dark_mode = prev;
                    show_toast(&ui, &rt, "Mode tampilan belum tersimpan.", 2);
                    return;
                }
                state.store.data.dark_mode
            };
            refresh_ui(&ui, &rt.borrow());
            show_toast(
                &ui,
                &rt,
                if enabled { "Mode gelap aktif 🌙" } else { "Mode terang aktif ☀️" },
                3,
            );
        });
    }

    // Theme Palette
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
        ui.on_select_theme(move |idx| {
            let Some(ui) = weak.upgrade() else { return };
            let chosen = (idx.clamp(0, 3)) as u8;
            {
                let mut state = rt.borrow_mut();
                let prev = state.store.data.theme_index;
                state.store.data.theme_index = chosen;
                if state.store.save().is_err() {
                    state.store.data.theme_index = prev;
                    show_toast(&ui, &rt, "Tema belum tersimpan.", 2);
                    return;
                }
            }
            refresh_ui(&ui, &rt.borrow());
            let name = match chosen {
                1 => "Tema Matcha aktif 🍵",
                2 => "Tema Sakura aktif 🌸",
                3 => "Tema Langit aktif ☁️",
                _ => "Tema Mentari aktif 🌻",
            };
            show_toast(&ui, &rt, name, 0);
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
                if hidden { "Saldo disamarkan" } else { "Saldo ditampilkan" },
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
            let state = rt.borrow();
            if ordered_active_goals(&state.store.data).is_empty() {
                drop(state);
                ui.invoke_open_create_goal_dialog();
                return;
            }
            let today_saved = today_deposited(&state.store.data.entries, Local::now());
            let rem = state.store.data.daily_mission_target.saturating_sub(today_saved);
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
            let state = rt.borrow();
            let active = ordered_active_goals(&state.store.data);
            if active.is_empty() {
                drop(state);
                show_toast(&ui, &rt, "Buat target aktif dulu sebelum catat pengeluaran.", 2);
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
            let state = rt.borrow();
            let ordered = ordered_active_goals(&state.store.data);
            if ordered.len() < 2 {
                drop(state);
                show_toast(&ui, &rt, "Perlu minimal 2 target aktif untuk pindah saldo.", 2);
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
            ui.set_show_goal_dialog(true);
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
                let Some(goal) = state.store.data.goals.iter().find(|g| g.id == goal_id as u64) else {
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
            ui.set_show_goal_dialog(true);
        });
    }

    {
        let rt = Rc::clone(&runtime);
        ui.on_goal_deadline_changed(move |_| {
            rt.borrow_mut().deadline_modified = true;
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
                show_toast(&ui, &rt, "Buat minimal satu target aktif terlebih dahulu.", 2);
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
            refresh_ui(&ui, &rt.borrow());
            show_deposit_outcome_toast(&ui, &rt, &outcome, amount);
        });
    }

    // Save Withdrawal
    {
        let rt = Rc::clone(&runtime);
        let weak = ui.as_weak();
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
                if pinned { "Target disematkan ke utama ★" } else { "Semat target dilepas" },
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
                let Some(archived) = toggle_archive_goal(&mut state.store.data, goal_id.max(0) as u64)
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
                let outcome = match execute_recurring_plan(&mut state.store.data, pid, now_seconds()) {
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
                if active { "Jadwal rutin diaktifkan 📅" } else { "Jadwal rutin dijeda" },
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
                    PendingConfirm::DeleteGoal(gid) => match delete_goal(&mut state.store.data, gid) {
                        Ok(_) => Some(("Target berhasil dihapus".into(), 3)),
                        Err(e) => {
                            show_toast(&ui, &rt, e, 2);
                            return;
                        }
                    },
                    PendingConfirm::DeleteEntry(eid) => match delete_entry(&mut state.store.data, eid) {
                        Ok(_) => Some(("Transaksi dibatalkan & saldo disesuaikan".into(), 3)),
                        Err(e) => {
                            show_toast(&ui, &rt, e, 2);
                            return;
                        }
                    },
                    PendingConfirm::DeletePlan(pid) => match delete_recurring_plan(&mut state.store.data, pid) {
                        Ok(_) => Some(("Rencana nabung rutin dihapus".into(), 3)),
                        Err(e) => {
                            show_toast(&ui, &rt, e, 2);
                            return;
                        }
                    },
                    PendingConfirm::RestoreBackup(fname) => {
                        match state.store.restore_backup(&export_dir, &fname) {
                            Ok(count) => Some((format!("Cadangan dipulihkan ({count} target) ✨"), 1)),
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
        ui.on_select_week_day(move |idx| {
            let Some(ui) = weak.upgrade() else { return };
            rt.borrow_mut().selected_week_day = idx.clamp(0, 6) as usize;
            refresh_ui(&ui, &rt.borrow());
        });
    }

    {
        let weak = ui.as_weak();
        ui.on_update_amount_preview(move |raw| {
            if let Some(ui) = weak.upgrade() {
                let preview = parse_rupiah_input(&raw)
                    .map(format_rupiah)
                    .unwrap_or_default();
                ui.set_amount_preview(preview.into());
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
                _ => {}
            }
        }
    }

    ui.run()?;
    Ok(())
}

#[cfg(not(target_os = "android"))]
pub fn run_desktop() {
    if let Err(error) = run_app(storage_path(), backup_dir(), None, None, None) {
        eprintln!("Saku gagal dibuka: {error}");
    }
}

#[cfg(target_os = "android")]
fn call_android_activity_void(app: &slint::android::AndroidApp, method_name: &jni::strings::JNIStr) {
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
#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    let bg_hook: BgHookSlot = Rc::new(RefCell::new(None));
    let hook_listener = Rc::clone(&bg_hook);
    if let Err(error) = slint::android::init_with_event_listener(app.clone(), move |event| {
        use slint::android::android_activity::{MainEvent, PollEvent};
        if matches!(event, PollEvent::Main(MainEvent::Pause | MainEvent::Stop))
            && let Some(cb) = hook_listener.borrow().as_ref()
        {
            cb();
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
    if let Err(error) = run_app(
        data_path,
        export_dir,
        Some(bg_hook),
        Some(Box::new(move || {
            call_android_activity_void(&app_show_kbd, jni::jni_str!("requestShowKeyboard"))
        })),
        Some(Box::new(move || {
            call_android_activity_void(&app_hide_kbd, jni::jni_str!("requestHideKeyboard"))
        })),
    ) {
        eprintln!("Saku gagal dibuka: {error}");
    }
}
