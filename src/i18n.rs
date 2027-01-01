use crate::models::{HoursBasis, Language, Month, PaymentFrequency, Precision, TaxSettings};

/// Runtime dictionary. English literals are the stable keys already used by the
/// interface; Russian is exhaustive for every user-facing string we call
/// through this function. Technical tokens (GROSS, NET, BYN, brand, codes)
/// deliberately stay unchanged.
pub fn tr(lang: Language, en: &'static str) -> &'static str {
    if lang == Language::English {
        return en;
    }
    match en {
        "PERSONAL LEDGER" => "ЛИЧНЫЙ УЧЁТ",
        "COMPENSATION INPUT" => "ВВОД ДОХОДА",
        "BASE SALARY" => "БАЗОВАЯ ЗАРПЛАТА",
        "01 / FIXED" => "01 / ФИКС",
        "GROSS AMOUNT" => "СУММА GROSS",
        "OVERTIME HOURS" => "ЧАСЫ ПЕРЕРАБОТКИ",
        "RATE" => "КОЭФФИЦИЕНТ",
        "Other payments" => "Другие выплаты",
        "TAXES" => "НАЛОГИ",
        "MONTHLY SUMMARY" => "СВОДКА ЗА МЕСЯЦ",
        "HOURLY PAY" => "ОПЛАТА ЗА ЧАС",
        "GROSS" => "GROSS",
        "NET" => "NET",
        "TARGET" => "ЦЕЛЬ",
        "AUTO" => "АВТО",
        "AVG" => "СРЕДН",
        "OVERTIME" => "ПЕРЕРАБОТКА",
        "OVERTIME PAY" => "ОПЛАТА ПЕРЕРАБОТКИ",
        "Working days" => "Рабочие дни",
        "Total hours = selected regular hours + actual overtime. The overtime multiplier is still applied inside the hourly-rate formula." => "Всего часов = выбранные обычные часы + фактическая переработка. Коэффициент переработки по-прежнему применяется в часовой формуле.",
        "Working hours" => "Рабочие часы",
        "Overtime hours" => "Часы переработки",
        "Base salary" => "Базовая зарплата",
        "Gross amount" => "Сумма GROSS",
        "Gross overtime rate" => "Грязная ставка переработки",
        "Gross hourly rate" => "Грязная часовая ставка",
        "Own gross rate for one overtime hour, before the RATE multiplier" => "Своя грязная ставка за час переработки до умножения на КОЭФФИЦИЕНТ",
        "Own overtime rate (GROSS per hour)" => "Своя ставка переработки (GROSS за час)",
        "OWN OVERTIME RATE · GROSS / H" => "СВОЯ СТАВКА · GROSS / Ч",
        "Not set · old overtime share is shown" => "Не задана · показывается прежняя доля переработки",
        "Set · overtime is paid at rate × coefficient" => "Задана · переработка оплачивается как ставка × коэффициент",
        "Your rate is already included in the entered GROSS" => "Ваша ставка уже входит во введённый GROSS",
        "Your rate is paid on top of the base" => "Ваша ставка начисляется сверх базы",
        "Net" => "Чистыми",
        "Gross" => "Грязными",
        "GROSS BYN" => "GROSS BYN",
        "NET BYN" => "NET BYN",
        "Taxes" => "Налоги",
        "Trade union" => "Профсоюз",
        "Deduction" => "Вычет",
        "children" => "детей",
        "New payment" => "Новая выплата",
        "Quick presets" => "Быстрые пресеты",
        "Weekly schedule" => "Недельный график",
        "Rate and progressive scale" => "Ставка и прогрессивная шкала",
        "New Year's Day" => "Новый год",
        "New Year's Day (Day 2)" => "Новый год (2-й день)",
        "Orthodox Christmas" => "Православное Рождество",
        "Women's Day" => "Женский день",
        "Catholic Easter" => "Католическая Пасха",
        "Orthodox Easter" => "Православная Пасха",
        "Radunitsa" => "Радуница",
        "Labour Day" => "Праздник труда",
        "Victory Day" => "День Победы",
        "Independence Day" => "День Независимости",
        "October Revolution Day" => "День Октябрьской революции",
        "Catholic Christmas" => "Католическое Рождество",
        "Base value and deduction eligibility" => "Базовая величина и право на вычет",
        "Number of children and deduction per child" => "Количество детей и вычет на ребёнка",
        "Mandatory withholdings" => "Обязательные удержания",
        "Working hours for each day of the week" => "Рабочие часы для каждого дня недели",
        "Ready-made tax presets" => "Готовые налоговые пресеты",
        "◈ — floating holidays are calculated automatically" => "◈ — плавающие праздники рассчитываются автоматически",
        "Monthly pay history" => "История выплат по месяцам",
        "Rounding precision" => "Точность округления",
        "Language" => "Язык",
        "English" => "English",
        "Русский" => "Русский",
        "Interface language" => "Язык интерфейса",
        "Switch interface language between English and Russian" => "Переключить язык интерфейса между English и Русский",
        "Choose how many digits after the decimal comma are kept in final results." => "Выберите, сколько знаков после запятой сохраняется в итоговых результатах.",
        "Applies to every month, hourly rate, tax and norm. The selected precision is saved immediately." => "Действует для всех месяцев, часовых ставок, налогов и норм. Выбранная точность сохраняется сразу.",
        "Show rounding to hundredths" => "Показывать округление до сотых",
        "On · BYN amounts and money rates have 2 decimal places" => "Вкл. · суммы BYN и денежные ставки показываются с 2 знаками",
        "Off · BYN amounts follow the selected precision" => "Выкл. · суммы BYN показываются с выбранной точностью",
        "Display only. Calculations and saved norms and targets keep the selected rounding precision." => "Только отображение. Расчёты, сохранённые нормы и цели сохраняют выбранную точность округления.",
        "Intermediate calculations keep their guard digits. Entered norms and targets are rounded to the selected places." => "Промежуточные вычисления сохраняют запасные знаки. Введённые нормы и цели округляются до выбранного числа знаков.",
        "Additional settings" => "Дополнительные настройки",
        "Select a section to open it in a separate window." => "Выберите раздел, чтобы открыть его в отдельном окне.",
        "Income tax (NDFL)" => "Налог на доходы (НДФЛ)",
        "Withhold income tax" => "Удерживать налог на доходы",
        "Rate" => "Ставка",
        "Progressive" => "Прогрессивная",
        "Above" => "Порог",
        "Standard deduction" => "Стандартный вычет",
        "Apply when income ≤ 31.35 × base value" => "Применять при доходе ≤ 31,35 × базовой величины",
        "Base value" => "Базовая величина",
        "Children" => "Дети",
        "Count" => "Количество",
        "Per child" => "На ребёнка",
        "FSZN & trade union" => "ФСЗН и профсоюз",
        "Standard" => "Стандартный",
        "No deductions" => "Без вычетов",
        "Income tax only" => "Только подоходный налог",
        "No taxes" => "Без налогов",
        "Choose a ready-made tax preset." => "Выберите готовый налоговый пресет.",
        "The preset changes only taxes and withholdings; the weekly schedule stays unchanged." => "Пресет меняет только налоги и удержания; недельный график остаётся прежним.",
        "FSZN 1%" => "ФСЗН 1%",
        "Trade union 1%" => "Профсоюз 1%",
        "Work schedule" => "График работы",
        "Hours per day for each day of the week" => "Часы в день для каждого дня недели",
        "Reset to defaults" => "Сбросить по умолчанию",
        "Apply" => "Применить",
        "Cancel" => "Отмена",
        "Save" => "Сохранить",
        "Yes" => "Да",
        "No" => "Нет",
        "Close" => "Закрыть",
        "Close window" => "Закрыть окно",
        "Name" => "Название",
        "Amount" => "Сумма",
        "Frequency" => "Периодичность",
        "Once a month" => "Раз в месяц",
        "Weekdays" => "По будням",
        "Weekends" => "По выходным",
        "Custom" => "Выбранные дни",
        "Optional" => "Необязательно",
        "Taxed" => "Облагается налогом",
        "Other payments tax" => "Налог с других выплат",
        "Add payment" => "Добавить выплату",
        "Edit payment" => "Изменить выплату",
        "Delete payment" => "Удалить выплату",
        "Delete" => "Удалить",
        "Are you sure you want to delete this payment?" => "Удалить эту выплату?",
        "No payments yet. Tap + to add one." => "Выплат пока нет. Нажмите +, чтобы добавить.",
        "No records yet. Enter an amount for a month to see it here." => "Записей пока нет. Введите сумму за месяц, чтобы увидеть её здесь.",
        "Monthly timesheet" => "Табель за месяц",
        "Regular hours basis" => "База обычных часов",
        "REGULAR HOURS BASIS" => "БАЗА ОБЫЧНЫХ ЧАСОВ",
        "Actual month hours" => "Фактические часы месяца",
        "Average monthly hours" => "Средние часы в месяц",
        "Choose which regular hours count toward the hourly rate and hour totals. Overtime always stays actual." => "Выберите, какие обычные часы учитывать в часовой ставке и итоге часов. Переработка всегда остаётся фактической.",
        "Regular hours only. Timesheet edits and overtime are excluded." => "Только обычные часы. Правки табеля и переработка не входят.",
        "No scheduled regular hours. Set a norm or use actual month hours." => "Плановых обычных часов нет. Задайте норму или используйте фактические часы месяца.",
        "Manual monthly norm" => "Ручная месячная норма",
        "Edit norm" => "Изменить норму",
        "Reset to auto" => "Вернуть автонорму",
        "Hours / month" => "Часов / месяц",
        "AUTOMATIC NORM" => "АВТОНОРМА",
        "CUSTOM NORM" => "СВОЯ НОРМА",
        "Overtime" => "Переработка",
        "Day" => "День",
        "Holidays this month" => "Праздники этого месяца",
        "floating holidays are calculated automatically" => "плавающие праздники рассчитываются автоматически",
        "Period" => "Период",
        "Month" => "Месяц",
        "Year" => "Год",
        "Today" => "Сегодня",
        "Select period" => "Выбрать период",
        "CURRENT" => "ТЕКУЩИЙ",
        "GROSS LOCKED TO TARGET" => "GROSS ЗАФИКСИРОВАН ПО ЦЕЛИ",
        "TARGET SAVED · GROSS UNAVAILABLE" => "ЦЕЛЬ СОХРАНЕНА · GROSS НЕДОСТУПЕН",
        "RATE NOT APPLIED — NEEDS PAID HOURS AND WITHHOLDINGS BELOW 100%" => "СТАВКА НЕ ПРИМЕНЕНА — НУЖНЫ ОПЛАЧИВАЕМЫЕ ЧАСЫ И УДЕРЖАНИЯ МЕНЬШЕ 100%",
        "MANUAL GROSS" => "РУЧНОЙ GROSS",
        "Reset hourly target and return to manual gross" => "Сбросить часовую цель и вернуться к ручному GROSS",
        "Gross amount, calculated from hourly rate" => "Сумма GROSS, рассчитанная из часовой ставки",
        "Gross amount, calculated from base and overtime" => "Сумма GROSS, рассчитанная из базы и переработки",
        "Edit overtime rate" => "Изменить коэффициент переработки",
        "Overtime rate" => "Коэффициент переработки",
        "Net hourly rate per hour" => "Чистая ставка за час",
        "Net is the editable target." => " NET — редактируемая цель.",
        "Daily limit: weekdays 4 h, weekends 12 h." => "Лимит в день: будни 4 ч, выходные 12 ч.",
        "Over the daily limit" => "Превышен дневной лимит",
        "Enter a monthly norm from 0.01 to 744 hours." => "Введите месячную норму от 0,01 до 744 часов.",
        "Linked to GROSS hourly pay · updates automatically" => "Связана с GROSS оплаты за час · обновляется автоматически",
        "Linked · included in the entered GROSS" => "Связана · входит во введённый GROSS",
        "Linked to the hourly target · reference rate" => "Связана с целью · расчётная справочная ставка",
        "Link own rate to gross hourly pay" => "Связать свою ставку с GROSS оплаты за час",
        "LINKED" => "СВЯЗАНА",
        "Share timesheet image" => "Поделиться изображением табеля",
        "Preparing image…" => "Подготовка изображения…",
        "Sharing is unavailable on this device." => "Отправка недоступна на этом устройстве.",
        "Could not create the timesheet image." => "Не удалось создать изображение табеля.",
        "Could not open the share menu." => "Не удалось открыть меню «Поделиться».",
        "Add holiday" => "Добавить праздник",
        "New holiday" => "Новый праздник",
        "Day of month" => "День месяца",
        "Holiday name" => "Название праздника",
        "Repeat every year" => "Повторять каждый год",
        "Custom holiday" => "Свой праздник",
        "YEARLY" => "ЕЖЕГОДНО",
        "Delete holiday" => "Удалить праздник",
        "Enter a valid day of this month." => "Укажите день, который есть в этом месяце.",
        "A holiday already exists on this date." => "На эту дату уже есть праздник.",
        "Name is too long." => "Слишком длинное название.",
        "A one-off holiday applies to this year only. A yearly holiday repeats in every year." => "Разовый праздник действует только в этом году. Ежегодный повторяется каждый год.",
        "The holiday is saved immediately and recalculates working days and the automatic norm." => "Праздник сохраняется сразу и пересчитывает рабочие дни и автоматическую норму.",
        "Previous page" => "Предыдущая страница",
        "Next page" => "Следующая страница",
        "Add" => "Добавить",
        "Share" => "Поделиться",
        _ => en,
    }
}

pub fn month_name(lang: Language, month: Month) -> &'static str {
    match lang {
        Language::English => month.name_en(),
        Language::Russian => [
            "Январь", "Февраль", "Март", "Апрель", "Май", "Июнь",
            "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь",
        ][month as usize],
    }
}

pub fn month_name_upper(lang: Language, month: Month) -> &'static str {
    match lang {
        Language::English => month.name_en_upper(),
        Language::Russian => [
            "ЯНВАРЬ", "ФЕВРАЛЬ", "МАРТ", "АПРЕЛЬ", "МАЙ", "ИЮНЬ",
            "ИЮЛЬ", "АВГУСТ", "СЕНТЯБРЬ", "ОКТЯБРЬ", "НОЯБРЬ", "ДЕКАБРЬ",
        ][month as usize],
    }
}

pub fn month_genitive(lang: Language, month: Month) -> &'static str {
    match lang {
        Language::English => month.name_en(),
        Language::Russian => [
            "января", "февраля", "марта", "апреля", "мая", "июня",
            "июля", "августа", "сентября", "октября", "ноября", "декабря",
        ][month as usize],
    }
}

pub fn weekday_names(lang: Language) -> [&'static str; 7] {
    match lang {
        Language::English => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
        Language::Russian => ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"],
    }
}

pub fn precision_label(lang: Language, value: Precision) -> &'static str {
    match (lang, value) {
        (Language::English, Precision::Thousandths) => "Thousandths",
        (Language::English, Precision::TenThousandths) => "Ten-thousandths",
        (Language::English, Precision::HundredThousandths) => "Hundred-thousandths",
        (Language::Russian, Precision::Thousandths) => "Тысячные",
        (Language::Russian, Precision::TenThousandths) => "Десятитысячные",
        (Language::Russian, Precision::HundredThousandths) => "Стотысячные",
    }
}

pub fn precision_description(lang: Language, value: Precision) -> String {
    let count = value.decimals();
    let sample = match value {
        Precision::Thousandths => "2 387,312",
        Precision::TenThousandths => "2 387,3123",
        Precision::HundredThousandths => "2 387,31235",
    };
    match lang {
        Language::English => format!("{count} decimal places · {sample}"),
        Language::Russian => format!("{count} {} после запятой · {sample}", if count == 5 { "знаков" } else { "знака" }),
    }
}

pub fn hours_basis_label(lang: Language, value: HoursBasis) -> &'static str {
    match value {
        HoursBasis::Actual => tr(lang, "Actual month hours"),
        HoursBasis::Average => tr(lang, "Average monthly hours"),
    }
}

pub fn frequency_label(lang: Language, value: PaymentFrequency) -> &'static str {
    match value {
        PaymentFrequency::Monthly => tr(lang, "Once a month"),
        PaymentFrequency::Weekdays => tr(lang, "Weekdays"),
        PaymentFrequency::Weekends => tr(lang, "Weekends"),
        PaymentFrequency::Custom => tr(lang, "Custom"),
    }
}

pub fn tax_preset_label(lang: Language, value: crate::settings::TaxPreset) -> &'static str {
    match value {
        crate::settings::TaxPreset::Standard => tr(lang, "Standard"),
        crate::settings::TaxPreset::NoDeductions => tr(lang, "No deductions"),
        crate::settings::TaxPreset::NdflOnly => tr(lang, "Income tax only"),
        crate::settings::TaxPreset::NoTaxes => tr(lang, "No taxes"),
    }
}

pub fn tax_summary(lang: Language, tax: &TaxSettings) -> String {
    let mut parts = Vec::new();
    if tax.ndfl_enabled { parts.push(match lang { Language::English => "NDFL", Language::Russian => "НДФЛ" }); }
    if tax.fszn_enabled { parts.push(match lang { Language::English => "FSZN", Language::Russian => "ФСЗН" }); }
    if tax.union_enabled { parts.push(match lang { Language::English => "Trade union", Language::Russian => "Профсоюз" }); }
    if parts.is_empty() {
        match lang { Language::English => "No withholdings".into(), Language::Russian => "Без удержаний".into() }
    } else {
        parts.join(" + ")
    }
}

pub fn reset_norm_aria(lang: Language, year: i32, basis: HoursBasis) -> String {
    match lang {
        Language::English => {
            let kept = match basis { HoursBasis::Average => "average hours", HoursBasis::Actual => "actual month hours" };
            format!("Reset norm for {year} to automatic and keep {kept} selected")
        }
        Language::Russian => {
            let kept = match basis { HoursBasis::Average => "средние часы", HoursBasis::Actual => "фактические часы месяца" };
            format!("Вернуть автонорму для {year} и сохранить выбор: {kept}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_russian_dynamic_label_is_nonempty() {
        for month in Month::ALL {
            assert!(!month_name(Language::Russian, month).is_empty());
            assert!(!month_name_upper(Language::Russian, month).is_empty());
            assert!(!month_genitive(Language::Russian, month).is_empty());
        }
        for value in Precision::ALL {
            assert!(!precision_label(Language::Russian, value).is_empty());
            assert!(precision_description(Language::Russian, value).contains("знак"));
        }
        assert_eq!(tax_summary(Language::English, &TaxSettings::default()), "NDFL + FSZN");
        assert_eq!(tax_summary(Language::Russian, &TaxSettings::default()), "НДФЛ + ФСЗН");
    }

    #[test]
    fn technical_tokens_and_default_language_stay_stable() {
        assert_eq!(tr(Language::English, "Monthly pay history"), "Monthly pay history");
        assert_eq!(tr(Language::Russian, "GROSS"), "GROSS");
        assert_eq!(tr(Language::Russian, "BYN"), "BYN");
        assert_eq!(Language::default(), Language::English);
    }

    #[test]
    fn rounding_label_describes_rounding_in_both_languages() {
        assert_eq!(
            tr(Language::English, "Show rounding to hundredths"),
            "Show rounding to hundredths"
        );
        assert_eq!(
            tr(Language::Russian, "Show rounding to hundredths"),
            "Показывать округление до сотых"
        );
        assert_ne!(
            tr(Language::Russian, "Show money to hundredths"),
            "Показывать деньги до сотых"
        );
    }
}
