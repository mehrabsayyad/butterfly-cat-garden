//! The twenty garden species: ids, names, and relative sizes.
//! Ids match the web garden's collection export.

pub struct Species {
    pub id: &'static str,
    /// Shown nowhere yet; kept because it is the garden's own naming and the
    /// tray tooltip is the natural place for it later.
    #[allow(dead_code)]
    pub name: &'static str,
    pub size: f32,
}

pub const SPECIES: &[Species] = &[
    Species { id: "sulphur", name: "پروانه‌ی لیمویی", size: 1.0 },
    Species { id: "common-blue", name: "پروانه‌ی آبی گندم‌زار", size: 0.95 },
    Species { id: "monarch", name: "پروانه‌ی شهریار", size: 1.1 },
    Species { id: "purple-emperor", name: "امپراتور بنفش", size: 1.15 },
    Species { id: "painted-lady", name: "بانوی رنگ‌شده", size: 1.0 },
    Species { id: "swallowtail", name: "دم‌چلچله‌ای", size: 1.2 },
    Species { id: "moth-moon", name: "شاپرک ماه", size: 1.25 },
    Species { id: "white-cabbage", name: "سفید بال‌کلم", size: 0.9 },
    Species { id: "fiery", name: "پروانه‌ی آتشین", size: 0.8 },
    Species { id: "turquoise", name: "اقیانوس فیروزه‌ای", size: 1.3 },
    Species { id: "golden", name: "پروانه‌ی خورشید طلایی", size: 1.1 },
    Species { id: "sable", name: "شب‌پره‌ی قهوه‌ای", size: 0.95 },
    Species { id: "peacock", name: "پروانه‌ی چشم‌طاووسی", size: 1.05 },
    Species { id: "red-admiral", name: "دریاسالار سرخ", size: 1.0 },
    Species { id: "clouded-yellow", name: "ابری زرد", size: 0.95 },
    Species { id: "comma", name: "پروانه‌ی ویرگولی", size: 1.0 },
    Species { id: "silver-fritillary", name: "صدفی نقره‌فام", size: 1.15 },
    Species { id: "hummingbird-moth", name: "شاپرک مرغ‌مگس‌خوار", size: 0.85 },
    Species { id: "winter-moth", name: "شاپرک برفی", size: 0.9 },
    Species { id: "mountain-white", name: "سفید کوهستان", size: 1.0 },
];

pub const DEMO: &[&str] = &["monarch", "common-blue", "sulphur", "painted-lady"];

pub fn by_id(id: &str) -> Option<&'static Species> {
    SPECIES.iter().find(|s| s.id == id)
}
