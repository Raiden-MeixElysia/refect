//! Icon glyphs taken from the Rune icon catalog (rune::Icon), used across Refect.
use rune::Icon;

pub static SLIDERS: Icon = Icon {
    name: "sliders",
    view: 16.0,
    body: r#"<path d="M11.7778 4.66797H14.4444M11.7778 4.66797C11.7778 5.77254 10.8823 6.66797 9.77776 6.66797C8.67319 6.66797 7.77776 5.77254 7.77776 4.66797M11.7778 4.66797C11.7778 3.5634 10.8823 2.66797 9.77776 2.66797C8.67319 2.66797 7.77776 3.5634 7.77776 4.66797M1.55554 4.66797H7.77776M4.22221 11.3346H1.55554M4.22221 11.3346C4.22221 12.4392 5.11764 13.3346 6.22221 13.3346C7.32678 13.3346 8.22221 12.4392 8.22221 11.3346M4.22221 11.3346C4.22221 10.2301 5.11764 9.33464 6.22221 9.33464C7.32678 9.33464 8.22221 10.2301 8.22221 11.3346M14.4444 11.3346H8.22221" stroke="currentColor"/>"#,
};

pub static BULLET_LIST: Icon = Icon {
    name: "bullet-list",
    view: 20.0,
    body: r#"<path d="M9.58329 13.7497H17.0833M9.58329 6.24967H17.0833M6.24996 6.24967C6.24996 7.17015 5.50377 7.91634 4.58329 7.91634C3.66282 7.91634 2.91663 7.17015 2.91663 6.24967C2.91663 5.3292 3.66282 4.58301 4.58329 4.58301C5.50377 4.58301 6.24996 5.3292 6.24996 6.24967ZM6.24996 13.7497C6.24996 14.6701 5.50377 15.4163 4.58329 15.4163C3.66282 15.4163 2.91663 14.6701 2.91663 13.7497C2.91663 12.8292 3.66282 12.083 4.58329 12.083C5.50377 12.083 6.24996 12.8292 6.24996 13.7497Z" stroke="currentColor" stroke-linecap="square"/>"#,
};

pub static PLUS: Icon = Icon {
    name: "plus",
    view: 16.0,
    body: r#"<path d="M8 2.88867V13.1109" stroke="currentColor" stroke-linejoin="round"/><path d="M2.88867 8H13.1109" stroke="currentColor" stroke-linejoin="round"/>"#,
};

pub static SETTINGS_GEAR: Icon = Icon {
    name: "settings-gear",
    view: 16.0,
    body: r#"<path d="M7.99998 1.3335L14 4.66683V11.3335L7.99998 14.6668L2 11.3335V4.66683L7.99998 1.3335Z" stroke="currentColor"/><path d="M9.99998 8.00016C9.99998 9.10476 9.10458 10.0002 7.99998 10.0002C6.89538 10.0002 5.99998 9.10476 5.99998 8.00016C5.99998 6.89556 6.89538 6.00016 7.99998 6.00016C9.10458 6.00016 9.99998 6.89556 9.99998 8.00016Z" stroke="currentColor"/>"#,
};

pub static OUTLINE_AUDIO: Icon = Icon {
    name: "outline-audio",
    view: 14.0,
    body: r#"<path d="M2.29546 5.62775V8.37207M5.4318 1.96875V12.0312M8.56815 4.40801V9.59173M11.7045 5.62775V8.37207" stroke="currentColor" stroke-linecap="square"/>"#,
};

pub static CHEVRON_DOWN: Icon =
    Icon { name: "chevron-down", view: 16.0, body: r#"<path d="M5 6.5L8 9.5L11 6.5" stroke="currentColor"/>"# };

pub static APPEARANCE: Icon = Icon {
    name: "appearance",
    view: 16.0,
    body: r#"<path d="M2.00012 13.9997L13.9998 2" stroke="currentColor" stroke-linecap="square"/><path d="M2.00012 8.35278L8.3529 2" stroke="currentColor" stroke-linecap="square"/><path d="M2.00012 2.70586L2.70599 2" stroke="currentColor" stroke-linecap="square"/><path d="M7.64722 14.0012L14 7.64844" stroke="currentColor" stroke-linecap="square"/><path d="M13.2935 13.9988L13.9993 13.293" stroke="currentColor" stroke-linecap="square"/>"#,
};

pub static INFO: Icon = Icon {
    name: "info",
    view: 16.0,
    body: r#"<g transform="translate(2 2)"><path d="M12 12H0V0H12V12ZM1 1V11H11V1H1ZM6.5791 4.81641V9.37207H5.5791V5.81641H4.46777V4.81641H6.5791ZM6.85645 2.62891V3.62891H5.30078V2.62891H6.85645Z" fill="currentColor"/></g>"#,
};

pub static OUTLINE_ARROW_LEFT: Icon = Icon {
    name: "outline-arrow-left",
    view: 16.0,
    body: r#"<path d="M2.44442 7.99999H13.5555M6.22221 4.22222L2.44442 7.99999L6.22221 11.7778" stroke="currentColor"/>"#,
};

pub static MAGNIFYING_GLASS: Icon = Icon {
    name: "magnifying-glass",
    view: 16.0,
    body: r#"<path d="M14 14L10.3454 10.3454M6.88889 11.7778C9.58889 11.7778 11.7778 9.58889 11.7778 6.88889C11.7778 4.18889 9.58889 2 6.88889 2C4.18889 2 2 4.18889 2 6.88889C2 9.58889 4.18889 11.7778 6.88889 11.7778Z" stroke="currentColor"/>"#,
};

pub static CHECK: Icon = Icon {
    name: "check",
    view: 16.0,
    body: r#"<path d="M3.53613 8.17857L6.39328 11.75L12.4647 4.25" stroke="currentColor"/>"#,
};


pub static X_MARK: Icon = Icon {
    name: "x-mark",
    view: 16.0,
    body: r#"<path d="M4 4L12 12M12 4L4 12" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>"#,
};

pub static LIBRARY: Icon = Icon {
    name: "library",
    view: 16.0,
    body: r#"<path d="M3 2.5H5.5V13.5H3V2.5ZM6.8 2.5H9.3V13.5H6.8V2.5ZM10.6 3.1L12.9 2.4L15 13.1L12.7 13.8L10.6 3.1Z" stroke="currentColor" stroke-linejoin="round"/>"#,
};

pub static PENCIL: Icon = Icon {
    name: "pencil",
    view: 16.0,
    body: r#"<path d="M10.8 2.7L13.3 5.2L5.6 12.9L2.7 13.3L3.1 10.4L10.8 2.7Z" stroke="currentColor" stroke-linejoin="round"/><path d="M9.4 4.1L11.9 6.6" stroke="currentColor"/>"#,
};

pub static ELLIPSIS: Icon = Icon {
    name: "ellipsis",
    view: 16.0,
    body: r#"<path d="M3.5 8H3.6M8 8H8.1M12.5 8H12.6" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>"#,
};

pub static PANEL_LEFT: Icon = Icon {
    name: "panel-left",
    view: 16.0,
    body: r#"<path d="M2.5 3.5H13.5V12.5H2.5V3.5ZM6.2 3.5V12.5" stroke="currentColor" stroke-linejoin="round"/>"#,
};

pub static OUTLINE_ROTATE_CLOCKWISE: Icon = Icon {
    name: "outline-rotate-clockwise",
    view: 16.0,
    body: r#"<path d="M14.1992 8C14.1992 9.18669 13.8473 10.3467 13.188 11.3334C12.5288 12.3201 11.5917 13.0892 10.4953 13.5433C9.39897 13.9974 8.19257 14.1162 7.02868 13.8847C5.86479 13.6532 4.7957 13.0818 3.95658 12.2426C3.11747 11.4035 2.54602 10.3344 2.31451 9.17054C2.083 8.00666 2.20182 6.80026 2.65594 5.7039C3.11007 4.60754 3.87911 3.67047 4.8658 3.01118C5.85249 2.35189 7.01253 2 8.19922 2C9.87922 2 11.4859 2.66667 12.6926 3.82667L14.1992 5.33333M10.866 5.33333L14.1992 5.33333L14.1993 2" stroke="currentColor" stroke-linecap="square" stroke-linejoin="round"/>"#,
};


