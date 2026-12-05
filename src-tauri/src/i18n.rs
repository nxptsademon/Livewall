//! Strings shown by the backend itself (tray menu, notifications). The UI
//! has its own translations.

use livewall_core::autopause::PauseReason;

pub struct Strings {
    pub open: &'static str,
    pub pause: &'static str,
    pub mute: &'static str,
    pub next: &'static str,
    pub recent: &'static str,
    pub empty: &'static str,
    pub exit: &'static str,
    pub paused_title: &'static str,
    pub resumed_title: &'static str,
    pub resumed_body: &'static str,
    pub error_title: &'static str,
    pub import_title: &'static str,
    pub import_body: &'static str,
    reasons: [&'static str; 5],
}

impl Strings {
    pub fn reason(&self, reason: PauseReason) -> &'static str {
        match reason {
            PauseReason::Game => self.reasons[0],
            PauseReason::OnBattery => self.reasons[1],
            PauseReason::BatterySaver => self.reasons[2],
            PauseReason::LowBattery => self.reasons[3],
            _ => self.reasons[4],
        }
    }

    /// Fills `{imported}` and `{failed}` in the import summary.
    pub fn import_summary(&self, imported: usize, failed: usize) -> String {
        self.import_body
            .replace("{imported}", &imported.to_string())
            .replace("{failed}", &failed.to_string())
    }
}

static EN: Strings = Strings {
    open: "Open LiveWall",
    pause: "Pause wallpapers",
    mute: "Mute",
    next: "Next wallpaper",
    recent: "Recent wallpapers",
    empty: "No wallpapers yet",
    exit: "Exit",
    paused_title: "Wallpapers paused",
    resumed_title: "Wallpapers resumed",
    resumed_body: "Playback continues where it stopped.",
    error_title: "LiveWall",
    import_title: "Import finished",
    import_body: "{imported} added, {failed} failed.",
    reasons: [
        "A game is running.",
        "Running on battery power.",
        "Battery saver is on.",
        "The battery is low.",
        "A remote desktop session is active.",
    ],
};

static RU: Strings = Strings {
    open: "Открыть LiveWall",
    pause: "Приостановить обои",
    mute: "Без звука",
    next: "Следующие обои",
    recent: "Недавние обои",
    empty: "Обоев пока нет",
    exit: "Выход",
    paused_title: "Обои приостановлены",
    resumed_title: "Обои возобновлены",
    resumed_body: "Воспроизведение продолжается с места остановки.",
    error_title: "LiveWall",
    import_title: "Импорт завершён",
    import_body: "Добавлено: {imported}, ошибок: {failed}.",
    reasons: [
        "Запущена игра.",
        "Работа от батареи.",
        "Включена экономия заряда.",
        "Низкий заряд батареи.",
        "Активен удалённый рабочий стол.",
    ],
};

static UZ: Strings = Strings {
    open: "LiveWall'ni ochish",
    pause: "Fon rasmlarini to'xtatish",
    mute: "Ovozsiz",
    next: "Keyingi fon rasmi",
    recent: "So'nggi fon rasmlari",
    empty: "Hozircha fon rasmlari yo'q",
    exit: "Chiqish",
    paused_title: "Fon rasmlari to'xtatildi",
    resumed_title: "Fon rasmlari davom etmoqda",
    resumed_body: "Ijro to'xtagan joyidan davom etadi.",
    error_title: "LiveWall",
    import_title: "Import yakunlandi",
    import_body: "{imported} ta qo'shildi, {failed} ta xato.",
    reasons: [
        "O'yin ishga tushirilgan.",
        "Batareyadan ishlamoqda.",
        "Quvvat tejash yoqilgan.",
        "Batareya quvvati past.",
        "Masofaviy ish stoli seansi faol.",
    ],
};

/// Resolves a language setting (`"system"` or a code) to a string table.
pub fn strings(language: &str) -> &'static Strings {
    let code = if language == "system" {
        system_language()
    } else {
        language.to_string()
    };
    match code.split(['-', '_']).next().unwrap_or("") {
        "ru" => &RU,
        "uz" => &UZ,
        _ => &EN,
    }
}

/// The Windows display language as a BCP-47 code, e.g. `en-US`.
pub fn system_language() -> String {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buffer = [0u16; 85];
    let len = unsafe { GetUserDefaultLocaleName(&mut buffer) };
    if len > 1 {
        String::from_utf16_lossy(&buffer[..len as usize - 1])
    } else {
        "en-US".to_string()
    }
}
