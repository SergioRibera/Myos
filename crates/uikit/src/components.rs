//! Base components of the Penpot proposal. Each one renders every variant of
//! its Penpot component set (type × state × theme) from the props alone.

mod alert_card;
mod badge;
mod button;
mod charts;
mod chip;
mod cycle_calendar;
mod fit;
mod icon_button;
mod inputs;
mod kind_tile;
mod layout;
mod list;
mod muscle_map;
mod nav;
mod navigation;
mod overlay;
mod page;
mod pickers;
mod press;
mod progress;
mod qr;
mod select_option;
mod set_row;
mod states;
mod stepper;
mod suggestion_card;
mod switch;
mod sync_banner;
mod text;
mod theme_card;

pub use alert_card::{AlertCard, AlertKind};
pub use badge::{Avatar, AvatarSize, Badge, Signal, Tag};
pub use button::{Button, ButtonKind, ButtonSize};
pub use charts::{
    Bar, BarChart, HeatCell, Heatmap, LineChart, Projected, RangeBars, RangeRow, Span, Sparkline,
    Stack, StackedBars,
};
pub use chip::{Chip, ChipKind, Status};
pub use cycle_calendar::{CycleCalendar, CycleDayKind};
pub use icon_button::{IconButton, IconButtonKind};
pub use inputs::{
    KeyCap, NumberPicker, NumberStepper, ScaleSelector, SearchField, SegmentedControl,
    SegmentedStyle, Slider, TextField, TitleField,
};
pub use kind_tile::KindTile;
pub use layout::{Card, OnSurface, Screen, ThemeScope};
pub use list::{Leading, ListGroup, ListRow, SectionHeader, StatCard, StatSize, Trailing};
pub use muscle_map::{
    BodyRegion, BodyView, MuscleHit, MuscleMap, MuscleMapState, RegionState, Side,
};
pub use nav::{LargeTitle, NavBar, TabBar, TabItem};
pub use navigation::{
    AppShell, Destination, Logo, NavRail, PaneFocus, Sidebar, SplitView, UnderlineTab,
    UnderlineTabs,
};
pub use overlay::{
    Detent, Dialog, DialogKind, Overlays, Presentation, Reason, Sheet, TOAST_ACTION_DURATION,
    TOAST_DURATION, Toast, ToastHost, Toaster, WhySheet, use_overlays, use_provide_overlays,
    use_toaster,
};
pub use page::PageFrame;
pub use pickers::{DatePicker, PickerField, TimePicker};
pub use press::{keyboard_navigation, keys_free_for_screen};
pub use progress::{DayState, Meter, ProgressBar, ProgressRing, StepProgress, WeekDay, WeekStrip};
pub use qr::QrCode;
pub use select_option::SelectOption;
pub use set_row::{SetColumns, SetRow, SetState, SetTable};
pub use states::{Banner, BannerStyle, EmptyArt, EmptyState, ErrorState, Skeleton, Spinner};
pub use stepper::Stepper;
pub use suggestion_card::{SuggestionCard, SuggestionLabels, SuggestionState};
pub use switch::Switch;
pub use sync_banner::{SyncBanner, SyncStatus};
pub use text::{Text, Tone};
pub use theme_card::ThemeCard;

/// Callback with no payload, the shape every `on_*` prop of this crate uses:
/// `.on_press(move || count += 1)`.
pub type Action = freya::prelude::NoArgCallback<()>;
