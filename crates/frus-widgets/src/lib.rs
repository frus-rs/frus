// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus-widgets` — frus's declarative widget tree.
//!
//! An interface is described with composable widgets ([`Container`], [`Flex`],
//! [`Text`], [`TextField`], [`SingleChildScrollView`]) generic over a message type `Msg`, in the
//! Elm/iced message model. [`build_ui`] translates them into a layout, through
//! `frus-layout`, and then into a [`Ui`]: the [`Scene`] to draw, plus the hit-test maps
//! for clicking, focus and scrolling.
//!
//! The state retained between frames — hover and focus, scroll offsets, caret and
//! selection — lives in a [`Runtime`], keyed by widget identity.

#![deny(missing_docs)]

// The README's example is compiled and run by `cargo test --doc`, so it cannot rot.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
pub struct ReadmeDoctests;

mod actionbutton;
mod alert;
mod align;
mod animated;
#[cfg(feature = "images")]
mod animated_image;
mod animatedsize;
mod appbar;
mod aspectratio;
mod asyncbuild;
mod autocomplete;
mod autofill;
mod avatar;
mod badge;
mod banner;
mod barrier;
mod baseline;
mod bottomappbar;
mod bottomnavbar;
mod bottomsheet;
mod boxes;
mod breadcrumb;
mod button;
mod callback;
mod card;
mod carousel;
mod carouselm3;
mod chart;
mod checkbox;
mod chip;
mod clip;
mod collapsible;
mod collapsingheader;
mod colorpicker;
mod component;
mod connectivity;
mod constraints;
mod container;
mod controltile;
mod crossfade;
mod cupertinoactivity;
mod cupertinobutton;
mod cupertinocheckbox;
mod cupertinocolors;
mod cupertinocontextmenu;
mod cupertinocontextmenuaction;
mod cupertinodatepicker;
mod cupertinodialog;
mod cupertinoexpansiontile;
mod cupertinoformsection;
mod cupertinolistsection;
mod cupertinomenu;
mod cupertinonavbar;
mod cupertinopicker;
mod cupertinoradio;
mod cupertinorefresh;
mod cupertinoscrollbar;
mod cupertinosearchfield;
mod cupertinosegmented;
mod cupertinoslider;
mod cupertinoslidingsegmented;
mod cupertinoswitch;
mod cupertinotabbar;
mod cupertinotextfield;
mod cupertinotheme;
mod cupertinotimerpicker;
mod customlayout;
mod custompaint;
mod datatable;
mod datepicker;
mod datepickerdialog;
mod datetimepicker;
mod datetimerange;
mod dialog;
/// The **disabled state** every control shares: two colours and a four-part contract.
pub mod disabled;
/// Swipe-to-dismiss: the [`dismiss::Dismissible`] widget and its retained state.
pub mod dismiss;
mod divider;
mod dragdrop;
mod drawer;
mod drawerheader;
mod dropdown;
mod dropdownmenu;
mod dsl;
mod editing;
mod expanded;
mod expansionpanel;
mod fab;
mod filetree;
mod filters;
mod fittedbox;
mod flex;
mod flow;
mod focus;
mod focushighlight;
/// Form validation, pure and application-side: [`form::Rule`] and [`form::Form`].
pub mod form;
mod popscope;
mod shaderview;
mod sliver;
mod sliverfx;
mod slivergroup;
// Milestone 912: headers that collapse over a body that scrolls on its own.
mod nestedscroll;
mod sticky;
mod switcher;
mod system_ui;
pub use form::ErrorSummary;
mod fractional;
mod gesturedetector;
mod grid;
mod gridtile;
mod hero;
mod motion;
mod motionpatterns;
mod mouseregion;
mod opencontainer;
mod pointercapture;
mod presence;
// Documented inside (`host.rs`): an outer doc comment here would make its links resolve from
// this scope rather than from the module's.
mod animationhandle;
mod cornerbanner;
mod emptystate;
mod expandicon;
mod expandrail;
mod field;
mod glass;
pub mod host;
mod icon;
mod iconbutton;
mod icons;
mod image;
/// The software keyboard's vocabulary: which keys, and what the action key does.
pub mod ime;
mod ink;
mod inspector;
mod interaction;
mod interactive;
mod kanban;
mod kbd;
mod keys;
// Milestone 809: overlays and panels.
mod commandpalette;
mod contextmenu;
mod displayfeature;
mod hovercard;
mod keepalive;
mod keyboarddismiss;
mod keyed;
mod kpicard;
mod layoutbuilder;
mod lazy;
pub mod licenses;
mod list;
mod listener;
mod listtile;
mod loadingindicator;
mod local_task;
/// Which language the interface is in: [`locale::Locale`], [`locale::resolve`] and
/// [`locale::of`].
pub mod locale;
/// The words the framework itself says: [`localizations::Localizations`] and [`localizations::of`].
pub mod localizations;
#[cfg(feature = "lottie")]
mod lottie;
mod magnifier;
mod marquee;
mod media;
mod mediascope;
mod memory;
mod menu;
mod menubar;
// Alt+letter menu mnemonics (milestone 1008).
mod messenger;
mod mnemonic;
#[cfg(test)]
mod modal_cover_tests;
mod navbar;
mod navdrawer;
mod navigator;
mod navrail;
mod navscaffold;
mod notifier;
mod otpinput;
mod overflowbar;
mod overscroll;
mod pageselector;
mod pagetext;
mod pagetransitions;
mod pageview;
mod pagination;
mod paintcache;
mod physics;
mod placeholder;
mod platformview;
mod popover;
mod portal;
mod positioned;
mod prefs;
mod progressbar;
mod radio;
mod rating;
mod rebuilds;
/// Pull-to-refresh: the [`refresh::RefreshIndicator`] widget and its retained pull.
pub mod refresh;
mod region;
mod relayout;
// The fetch store is svg's and lottie's; `Remote` alone is also `AnimatedImage`'s.
#[cfg_attr(not(any(feature = "svg", feature = "lottie")), allow(dead_code))]
mod remote;
mod reorder;
mod reorderable;
mod resizable;
mod responsive;
mod restoration;
mod richtext;
mod rollingdigits;
mod rotatedbox;
mod router;
mod rowcolumn;
mod rowkeys;
mod runtime;
mod safearea;
mod scaffold;
mod scaffoldinfo;
mod scoped;
mod scroll;
mod scrollbehavior;
pub mod scrollnotification;
pub mod scrolloverlay;
mod scrollposition;
mod searchbar;
mod searchview;
mod segmented;
mod selectiontoolbar;
/// Stating what a widget **is** from outside it: the [`semantics::Semantics`] wrapper.
pub mod semantics;
#[cfg(test)]
mod shadowprobe;
mod shapes;
mod sheet;
mod shortcuts;
mod sidebar;
mod skeleton;
mod slider;
mod slidershape;
mod spacer;
mod sparkline;
mod spinner;
mod stack;
mod statuswatch;
mod stepper;
mod steps;
// Milestone 815: a conversation, and a questionnaire one step at a time.
mod chat;
mod stepform;
mod stretch;
#[cfg(feature = "svg")]
mod svg;
mod swipeactions;
mod switch;
mod table;
mod tablelayout;
mod tabs;
mod tapregion;
mod text;
mod textinput;
mod textservices;
mod wheelpicker;
// External textures: video, camera, maps, native views (milestone 793).
mod nested;
mod subtreemodes;
mod texture;
mod theme;
mod themebuilder;
mod themed;
mod themeextension;
mod timeline;
mod timepicker;
mod timepickerdialog;
mod titlebar;
mod toast;
mod toasthost;
mod toggleable;
mod togglebuttons;
mod tooltip;
mod transform;
mod transitions;
pub(crate) mod transparent;
mod tree;
mod twodimensional;
mod twopane;
mod ui;
mod undo;
mod visualdensity;
mod wavy;
#[cfg(feature = "webview")]
mod webview;
mod wheel;
mod widget;
mod widgetstate;
mod widgettheme;

// Milestone 786: the expressive Material 3 widgets, batch 1 — one module each.
mod buttongroup;
mod composite;
mod fabmenu;
mod fullscreendialog;
mod richtooltip;
mod selectionmode;
mod sidesheet;
mod splitbutton;
mod toolbar;
pub use buttongroup::{
    connected_inner_radius, standard_group_gap, ButtonGroup, ButtonGroupTheme, GroupSelection,
    CONNECTED_GROUP_GAP,
};
pub use fabmenu::{
    FabMenu, FabMenuColor, FabMenuTheme, FAB_MENU_CLOSE_GAP, FAB_MENU_CLOSE_SIZE,
    FAB_MENU_ITEM_GAP, FAB_MENU_ITEM_HEIGHT,
};
pub use fullscreendialog::{
    FullScreenDialog, FullScreenDialogTheme, FULL_SCREEN_DIALOG_HEADER_HEIGHT,
};
pub use richtooltip::{
    RichTooltip, RichTooltipTheme, RICH_TOOLTIP_ELEVATION, RICH_TOOLTIP_MAX_WIDTH,
    RICH_TOOLTIP_RADIUS,
};
pub use selectionmode::{
    SelectableItem, SelectionAppBar, SelectionController, SelectionTheme, SELECTION_CHECK_ROOM,
    SELECTION_CHECK_SIZE,
};
pub use sidesheet::{
    SideSheet, SideSheetTheme, SIDE_SHEET_ELEVATION, SIDE_SHEET_PADDING, SIDE_SHEET_RADIUS,
    SIDE_SHEET_WIDTH,
};
pub use splitbutton::{ButtonSize, SplitButton, SplitButtonTheme, SPLIT_BUTTON_GAP};
pub use toolbar::{
    HideOnScroll, Toolbar, ToolbarKind, ToolbarTheme, DOCKED_TOOLBAR_PADDING,
    FLOATING_TOOLBAR_ELEVATION, FLOATING_TOOLBAR_PADDING, TOOLBAR_EXTENT, TOOLBAR_ITEM_GAP,
};

pub use actionbutton::{BackButton, CloseButton, DrawerButton, EndDrawerButton};
pub use alert::{Alert, AlertKind};
pub use align::{Aligned, Center};
pub use animated::{
    AnimatedAlign, AnimatedContainer, AnimatedDefaultTextStyle, AnimatedFractionallySizedBox,
    AnimatedOpacity, AnimatedPadding, AnimatedPositioned, AnimatedRotation, AnimatedScale,
    AnimatedSlide, Opacity, TweenAnimationBuilder,
};
pub use animatedsize::{AnimatedSize, SizeAnimation};
pub use animationhandle::{decorative_animations_moving, tick_animations, AnimationHandle};
pub use appbar::{
    platform_centers_title, AppBar, AppBarSize, APP_BAR_HEIGHT, APP_BAR_MAX_TITLE_SCALE,
};
pub use aspectratio::AspectRatio;
pub use asyncbuild::{
    set_task_spawner, task_arrivals, tasks_in_flight, AsyncSnapshot, BoxedTask, Builder,
    ConnectionState, FutureBuilder, ListenableBuilder, MaybeSend, StreamBuilder, StreamSink,
    TaskSpawner, ValueListenableBuilder,
};
pub use autocomplete::Autocomplete;
pub use autofill::{AutofillGroup, AutofillHint};
pub use avatar::{CircleAvatar, AVATAR_RADIUS};
pub use badge::{Badge, Badged};
pub use banner::{MaterialBanner, BANNER_ELEVATION, BANNER_MIN_ACTION_BAR_HEIGHT};
pub use barrier::{
    AbsorbPointer, ExcludeSemantics, IgnorePointer, ModalBarrier, Offstage, Visibility,
};
pub use baseline::{Baseline, IgnoreBaseline};
pub use bottomappbar::{bar_spacer, notched_outline, BottomAppBar};
pub use bottomnavbar::{
    BottomNavigationBar, BottomNavigationBarItem, BottomNavigationBarLandscapeLayout,
    BottomNavigationBarTheme, BottomNavigationBarType, BOTTOM_NAVIGATION_BAR_HEIGHT,
};
pub use bottomsheet::BottomSheet;
pub use boxes::{ClipRect, ColoredBox, DecoratedBox, Padding};
pub use breadcrumb::Breadcrumb;
pub use button::{
    Button, ButtonStyle, IconAlignment, Variant, BUTTON_BORDER_WIDTH, BUTTON_ELEVATION,
    BUTTON_HEIGHT, BUTTON_ICON_SIZE, BUTTON_MIN_WIDTH, BUTTON_PADDING, BUTTON_TEXT_PADDING,
};
pub use callback::{Callback, IntoMsg};
pub use card::{Card, CardVariant, CARD_ELEVATION, CARD_MARGIN};
pub use carousel::CarouselView;
pub use carouselm3::{
    Carousel, CarouselItem, CarouselItemState, CarouselSizing, CarouselTheme, CAROUSEL_HEIGHT,
    CAROUSEL_ITEM_PADDING, CAROUSEL_RADIUS,
};
pub use chart::{BarChart, LineChart};
pub use chat::{
    chat_time, ChatComposer, ChatList, ChatListState, ChatMessage, ChatStrings, ChatTheme,
    MessageBubble, MessageStatus, TypingIndicator,
};
pub use checkbox::Checkbox;
pub use chip::{
    Chip, CHIP_BORDER_WIDTH, CHIP_HEIGHT, CHIP_ICON_SIZE, CHIP_LABEL_PADDING, CHIP_PADDING,
    CHIP_RADIUS,
};
pub use clip::{ClipOval, ClipPath, ClipRRect, ClipRSuperellipse};
pub use collapsible::{ControlAffinity, ExpansionTile};
pub use collapsingheader::{header_rect, CollapsingHeader, HeaderState, COLLAPSED_HEIGHT};
pub use colorpicker::ColorPicker;
pub use commandpalette::{
    fuzzy_match, CommandPalette, CommandPaletteState, CommandPaletteTheme, PaletteCommand,
    COMMAND_PALETTE_INSET_PADDING,
};
pub use component::{
    __set_intervals, back_blocked, component, intervals, rebuild_requested, request_rebuild,
    take_rebuild, take_rebuild_request, BuildContext, Component, Interval, IntoCleanup, Rebuild,
    State, StateContext, StateHandle, StateStore, StatefulWidget, StatelessWidget, UseRef,
    UseState,
};
pub use connectivity::{
    connectivity, install_connectivity_watch, report_connectivity, take_connectivity_change,
    Connectivity,
};
pub use constraints::{
    AxisConstraint, ConstrainedBox, ConstraintsTransform, ConstraintsTransformBox, Intrinsic,
    IntrinsicAxis, IntrinsicHeight, IntrinsicWidth, LimitedBox, Overflow, OverflowBox, SizedBox,
    SizedOverflowBox, UnconstrainedBox,
};
pub use container::Container;
pub use contextmenu::{ContextMenu, ContextMenuState};
pub use controltile::{CheckboxListTile, RadioListTile, SwitchListTile};
pub use crossfade::AnimatedCrossFade;
pub use cupertinoactivity::{
    AdaptiveProgressIndicator, CupertinoActivityIndicator, CupertinoLinearActivityIndicator,
    CUPERTINO_ACTIVITY_COLOR, CUPERTINO_ACTIVITY_RADIUS, CUPERTINO_LINEAR_ACTIVITY_HEIGHT,
};
pub use cupertinobutton::{
    CupertinoButton, CupertinoButtonSize, CupertinoButtonStyle, CUPERTINO_PRESSED_OPACITY,
    CUPERTINO_TINTED_OPACITY_DARK, CUPERTINO_TINTED_OPACITY_LIGHT,
};
pub use cupertinocheckbox::{AdaptiveCheckbox, CupertinoCheckbox};
pub use cupertinocolors::{
    CupertinoColors, CupertinoDynamicColor, CupertinoUserInterfaceLevelData,
};
pub use cupertinocontextmenu::{CupertinoContextMenu, CupertinoContextMenuState};
pub use cupertinocontextmenuaction::CupertinoContextMenuAction;
pub use cupertinodatepicker::{
    CupertinoDatePicker, CupertinoDatePickerMode, DateAndTime, CUPERTINO_DATE_PICKER_HEIGHT,
    CUPERTINO_DATE_PICKER_ITEM_EXTENT, CUPERTINO_DATE_PICKER_MAGNIFICATION,
    CUPERTINO_DATE_PICKER_SQUEEZE, CUPERTINO_DATE_PICKER_WIDTH,
};
pub use cupertinodialog::{
    CupertinoActionSheet, CupertinoActionSheetAction, CupertinoAlertDialog, CupertinoDialogAction,
    CUPERTINO_ALERT_WIDTH, CUPERTINO_MODAL_BARRIER,
};
pub use cupertinoexpansiontile::{CupertinoExpansionTile, ExpansionTileTransitionMode};
pub use cupertinoformsection::{CupertinoFormRow, CupertinoFormSection};
pub use cupertinolistsection::{CupertinoListSection, CupertinoListTile, CupertinoListTileChevron};
pub use cupertinomenu::{CupertinoMenuAnchor, CupertinoMenuDivider, CupertinoMenuItem};
pub use cupertinonavbar::{
    CupertinoNavigationBar, CupertinoSliverNavigationBar, CUPERTINO_NAV_BAR_BORDER,
    CUPERTINO_NAV_BAR_HEIGHT, CUPERTINO_NAV_BAR_LARGE_TITLE_EXTENSION,
};
pub use cupertinopicker::{
    CupertinoPicker, CupertinoPickerDefaultSelectionOverlay, CUPERTINO_PICKER_DIAMETER_RATIO,
    CUPERTINO_PICKER_HEIGHT, CUPERTINO_PICKER_OFF_CENTRE_OPACITY, CUPERTINO_PICKER_SQUEEZE,
};
pub use cupertinoradio::{AdaptiveRadio, CupertinoRadio};
pub use cupertinorefresh::{
    build_refresh_indicator, CupertinoSliverRefreshControl, RefreshControlState,
    RefreshIndicatorMode, REFRESH_INDICATOR_EXTENT, REFRESH_TRIGGER_PULL_DISTANCE,
};
pub use cupertinoscrollbar::CupertinoScrollbar;
pub use cupertinosearchfield::CupertinoSearchTextField;
pub use cupertinosegmented::CupertinoSegmentedControl;
pub use cupertinoslider::CupertinoSlider;
pub use cupertinoslidingsegmented::CupertinoSlidingSegmentedControl;
pub use cupertinoswitch::{AdaptiveSwitch, CupertinoSwitch};
pub use cupertinotabbar::{
    CupertinoTabBar, CupertinoTabBarItem, CUPERTINO_TAB_BAR_BORDER, CUPERTINO_TAB_BAR_HEIGHT,
};
pub use cupertinotextfield::{CupertinoTextField, OverlayVisibilityMode};
pub use cupertinotheme::{
    CupertinoTextTheme, CupertinoTextThemeData, CupertinoTheme, CupertinoThemeData,
};
pub use cupertinotimerpicker::{CupertinoTimerPicker, CupertinoTimerPickerMode};
pub use customlayout::{
    ChildAxis, ChildConstraints, ChildLayout, CustomLayout, CustomMultiChildLayout, LayoutFn,
};
pub use custompaint::CustomPaint;
pub use datatable::{
    compare_cells, page_count, page_range_label, page_rows, row_matches, sort_rows, DataTable,
};
pub use datepicker::DatePicker;
pub use datepickerdialog::{
    days_in_month, format_date, is_leap_year, month_lead_cells, parse_date, CalendarDate,
    DatePickerDialog, DatePickerDialogTheme, DatePickerEvent, DatePickerMode, DatePickerModel,
    DatePickerOutcome, YearPicker, DATE_PICKER_INSET_PADDING, DATE_PICKER_MIN_DAY_WIDTH,
    DATE_PICKER_WIDTH,
};
pub use datetimepicker::DateTimePicker;
pub use datetimerange::DateTimeRange;
pub use dialog::{
    ActionsAlignment, AlertDialog, Dialog, SimpleDialog, SimpleDialogOption, DIALOG_ELEVATION,
    DIALOG_INSET_PADDING, DIALOG_MIN_WIDTH, DIALOG_RADIUS,
};
pub use disabled::{
    disabled_container, disabled_content, disabled_mark, over_surface, DISABLED_CONTAINER_OPACITY,
    DISABLED_CONTENT_OPACITY,
};
pub use dismiss::{
    revealed_strip, DismissAxis, DismissDirection, DismissPhase, DismissSpec, DismissState,
    Dismissable, Dismissible, RevealSpec,
};
pub use divider::{Divider, VerticalDivider, DIVIDER_SPACE, DIVIDER_THICKNESS};
pub use dragdrop::{DragSource, DragTarget, Draggable, DropZone};
pub use drawer::{Drawer, DRAWER_RADIUS, DRAWER_WIDTH};
pub use drawerheader::{DrawerHeader, UserAccountsDrawerHeader, DRAWER_HEADER_HEIGHT};
pub use dropdown::{DropdownButton, DropdownOption};
pub use dropdownmenu::DropdownMenu;
pub use dsl::{button, center, expanded, flexible, keyed, spacer, text};
pub use editing::TextEditingController;
pub use emptystate::{EmptyState, EmptyStateTheme};
pub use expanded::{Expanded, FlexFit, Flexible};
pub use expandrail::{
    ExpandableNavigationRail, ExpandableRailTheme, RailDestination, RAIL_COLLAPSED_WIDTH,
    RAIL_EXPANDED_WIDTH,
};
pub use expansionpanel::{ExpansionPanel, ExpansionPanelList};
pub use fab::{FabSize, FloatingActionButton};
pub use field::{Addon, Field, FieldTheme, InputGroup, InputGroupTheme};
pub use filetree::{
    FileNode, FileNodeKind, FileTree, FileTreeTheme, FILE_TREE_INDENT, FILE_TREE_ROW_HEIGHT,
    FILE_TREE_TYPE_AHEAD_PAUSE,
};
pub use filters::{BackdropFilter, BackdropGroup, ColorFiltered, ImageFiltered, ShaderMask};
pub use fittedbox::FittedBox;
pub use flex::{Flex, ListBody, Wrap};
pub use flow::{Flow, FlowContext, FlowTransform};
pub use focus::{
    ExcludeFocus, ExcludeFocusTraversal, Focus, FocusTraversalGroup, FocusTraversalOrder,
};
pub use focushighlight::{FocusHighlightMode, FocusHighlightStrategy};
pub use fractional::FractionallySizedBox;
/// Custom fragment shaders (milestone 792): a WGSL `shade` function compiled once, its
/// uniforms and images set by name, painted by [`AnimatedShader`], [`ShaderMask::shader`]
/// or a scene's `shader_*` methods.
pub use frus_core::{
    ExternalPass, Shader, ShaderError, ShaderPaint, UniformError, UniformInfo, UniformKind,
    UniformValue, MAX_SHADER_IMAGES,
};
/// Lottie animations, drawn as vector paths (the `lottie` feature).
#[cfg(feature = "lottie")]
pub use frus_lottie::{Animation as LottieAnimation, AnimationHandle as LottieHandle, LottieError};
/// `#[derive(Routes)]`: an enum whose variants are the application's routes. See [`trait@Routes`].
pub use frus_macros::Routes;
/// `obfuscated!("…")` and `#[obfuscate_strings]`: hide string literals from a passive look at the
/// shipped binary (`strings`, `grep`, unzip), encrypting them at compile time and decrypting at
/// first use (milestone 876). Obfuscation, not secrecy — the key is in the binary. Pair with
/// `plain!`, the opt-out, to keep a literal visible.
pub use frus_macros::{obfuscate_strings, obfuscated};
pub use popscope::PopScope;
pub use tapregion::{
    nearest_within_boundary, DragBoundary, TapGroup, TapRegion, TapRegionArea, TapRegionSpec,
};

/// Keeps a single string literal visible inside an `#[obfuscate_strings]` scope — the opt-out.
///
/// ```
/// assert_eq!(frus_widgets::plain!("https"), "https");
/// ```
#[macro_export]
macro_rules! plain {
    ($literal:literal) => {
        $literal
    };
}
/// Animated GIF, WebP and PNG pictures, played (the `images` feature; GIF and WebP need
/// `gif` and `webp`).
#[cfg(feature = "images")]
pub use animated_image::AnimatedImage;
pub use cornerbanner::{Banner, BannerLocation};
pub use displayfeature::{
    avoid_bounds, closest_sub_screen, sub_screen, sub_screens_in_bounds, DisplayFeature,
    DisplayFeatureState, DisplayFeatureSubScreen, DisplayFeatureType, DisplayFeatures,
    MAX_DISPLAY_FEATURES,
};
pub use expandicon::ExpandIcon;
/// SVG pictures, drawn as vector paths (the `svg` feature).
#[cfg(feature = "svg")]
pub use frus_svg::{Svg, SvgError, SvgHandle};
pub use gesturedetector::{
    ButtonGestures, GestureDetector, PanAxis, PanEvent, ScaleEnd, ScaleEvent, ScaleStart,
    ScaleUpdate,
};
pub use glass::{GlassSurface, GlassTheme, GLASS_BLUR_SIGMA};
pub use grid::GridView;
pub use gridtile::{GridTile, GridTileBar, GRID_TILE_BAR_HEIGHT, GRID_TILE_BAR_TWO_LINE_HEIGHT};
pub use hero::{lerp_rect, Hero, HeroSpot};
pub use hovercard::{
    CardAlign, CardSide, HoverCard, HoverCardTheme, HoverCardTiming, HOVER_CARD_CLOSE_DELAY,
    HOVER_CARD_OPEN_DELAY, HOVER_CARD_TOUCH_DELAY,
};
pub use icon::Icon;
pub use iconbutton::{
    IconButton, IconButtonVariant, ICON_BUTTON_BORDER_WIDTH, ICON_BUTTON_ICON_SIZE,
    ICON_BUTTON_SIZE,
};
pub use icons::{AnimatedIconData, AnimatedIcons, IconData, IconStyle, Icons};
pub use image::{
    Image, ImageBytes, ImageIcon, ImagePlaceholder, State as ImageState, IMAGE_FADE,
    QUICK_DECODE_PIXELS,
};
pub use ime::{Capitalization, Ime, KeyboardType, TextInputAction, WebInput};
pub use ink::{InkStyle, InkWell, Ripples};
pub use inspector::{
    dump_tree, node_at, paint_highlight, paint_overlay as paint_inspector_overlay, InspectorNode,
};
pub use interaction::{Cursor, InputState, Interaction, Key, KeyResponse, Status, WidgetId};
pub use interactive::{InteractiveView, InteractiveViewer};
pub use kanban::{kanban_slot, Kanban};
pub use kbd::Kbd;
pub use keepalive::KeepAlive;
pub use keyboarddismiss::{KeyboardDismissBehavior, TapOutside};
pub use keyed::{ChildKey, Keyed};
#[doc(hidden)]
pub use keys::{__set_keys_held, __set_modifiers_held};
pub use keys::{key_held, keys_held, modifiers_held, KeyEvent, KeyEventKind, PhysicalKey};
pub use kpicard::{KpiCard, KpiCardTheme, KpiTrend};
pub use layoutbuilder::LayoutBuilder;
pub use licenses::{AboutDialog, AboutListTile, LicenseNotice, LicensePage, Package};
pub use list::{ListView, VirtualList};
pub use listener::{
    EventAnswer, KeyModifiers, Listener, ListenerEvent, ListenerEventKind, OrientationBuilder,
    PointerButton, PointerButtons, WheelEvent,
};
pub use listtile::{
    ListTile, LIST_TILE_DENSE_HEIGHTS, LIST_TILE_HEIGHTS, LIST_TILE_MIN_LEADING_WIDTH,
    LIST_TILE_MIN_VERTICAL_PADDING, LIST_TILE_PADDING_END, LIST_TILE_PADDING_START,
    LIST_TILE_TITLE_GAP,
};
pub use loadingindicator::{
    loading_shapes, loading_spring, LoadingIndicator, LoadingIndicatorTheme,
    LOADING_INDICATOR_ACTIVE_SIZE, LOADING_INDICATOR_SIZE,
};
pub use local_task::{
    __begin_frame, __set_frame_wake, local_tasks, request_frame, run_local_tasks, set_local_wake,
    spawn_local, TaskHandle, TaskScope,
};
pub use locale::Locale;
pub use localizations::{
    DatePickerDateOrder, DatePickerDateTimeOrder, English, French, German, Japanese, Localizations,
    Spanish, Thai, Vietnamese,
};
#[cfg(feature = "lottie")]
pub use lottie::Lottie;
pub use marquee::{
    Marquee, MarqueeMotion, MarqueeTheme, MARQUEE_GAP, MARQUEE_PAUSE, MARQUEE_VELOCITY,
};
pub use media::{
    Accessibility, AccessibilityOverrides, Brightness, Edges, MediaQuery, SurfaceGuard,
};
pub use mediascope::MediaScope;
pub use memory::{take_gpu_trim, trim_caches};
pub use menu::{MenuItem, PopupMenuButton};
pub use menubar::{MenuBar, MenuPath, SubmenuButton};
pub use mnemonic::{
    mnemonics_in_use, mnemonics_shown, set_mnemonics_apple_keyboard, set_mnemonics_shown,
    strip_mnemonic_markers, MnemonicVisibility,
};
pub use motion::MotionTheme;
pub use motionpatterns::{
    container_transform, ContainerColors, ContainerFrame, ContainerTransitionType, MotionPattern,
    MotionPose, MotionPreset, SharedAxis, Transition, TransitionTiming, SHARED_AXIS_SLIDE,
};
pub use mouseregion::{HoverEvent, HoverRegion, MouseRegion};
pub use navbar::NavigationBar;
pub use navdrawer::NavigationDrawer;
pub use navigator::Navigator;
pub use navrail::{BottomBar, DestinationIcon, NavigationDestination, NavigationRail, RailLabels};
pub use navscaffold::NavScaffold;
pub use nestedscroll::{split_nested_scroll, NestedScrollView};
pub use notifier::{ChangeNotifier, Listenable, Subscription, ValueNotifier};
pub use opencontainer::{OpenContainer, OpenContainerTheme};
pub use otpinput::{
    OtpInput, OtpInputTheme, OtpKind, OTP_BOX_HEIGHT, OTP_BOX_WIDTH, OTP_GAP, OTP_GROUP_GAP,
};
pub use overflowbar::OverflowBar;
pub use overscroll::{
    cross_axis as glow_cross_axis, edge_for, GlowEdge, OverscrollGlow, ScrollGlows,
};
pub use pageselector::{TabPageSelector, PAGE_DOT_GAP, PAGE_DOT_SIZE};
pub use pagetext::{PageList, PageText, PageWords};
pub use pagetransitions::{
    PagePose, PageTransitionsBuilder, PageTransitionsTheme, TransitionFrame,
    CUPERTINO_BARRIER_OPACITY,
};
pub use pageview::{PageSnap, PageView, PagedView, RestRows};
pub use pagination::Pagination;
pub use paintcache::PaintCache;
pub use physics::{
    page_of, page_target, snap_target, Ballistic, Landing, OverscrollIndicator,
    ScrollDecelerationRate, ScrollFeel, ScrollMetrics, ScrollPhysics, Scrollbars, UserScroll,
    CONSTANT_DECELERATION_FAST, MAX_FLING_VELOCITY, MIN_FLING_VELOCITY,
};
pub use placeholder::{Placeholder, PLACEHOLDER_COLOR, PLACEHOLDER_FALLBACK, PLACEHOLDER_STROKE};
pub use platformview::{
    platform_view_frame, platform_view_type_available, register_platform_view_type,
    set_platform_view_frame, AndroidView, PlatformView, PlatformViewCall, PlatformViewController,
    PlatformViewEvent, PlatformViewPlacement, PlatformViewSpec, UnsupportedView,
    ANDROID_VIEW_DEFAULT_HEIGHT, PLATFORM_VIEWS_SUPPORTED,
};
pub use pointercapture::{
    CaptureEvent, CaptureRule, CapturedButton, CapturedMotion, PointerCapture,
};
pub use popover::MenuAnchor;
pub use portal::{OverlayPortal, OverlayPresentation, Placement};
pub use positioned::{Positioned, Positioning};
#[doc(hidden)]
pub use prefs::{
    __install_prefs_storage, __prefs_storage_installed, __take_prefs_change, __use_memory_prefs,
    PrefsChange, PrefsMap, PrefsStorage,
};
pub use prefs::{prefs, Prefs, PrefsError, UsePref};
pub use presence::{AnimatedPresence, PresenceList, Staggered};
pub use progressbar::LinearProgressIndicator;
pub use radio::{Radio, RadioGroup};
pub use rating::Rating;
pub use rebuilds::{rebuild_count, rebuild_counts, take_frame_rebuilds};
pub use refresh::{RefreshIndicator, RefreshPhase, RefreshPull, RefreshSpec, Refreshable};
pub use region::{
    merge_text_stops, region_copy, region_ranges, RegionPoint, RegionSelection, SelectableText,
    SelectionArea, TextStop,
};
pub use relayout::LayoutCache;
pub use reorder::{
    nearest_reorder_slot, reflow_reorder_cards, reflow_reorder_columns, reorder_drop_after,
};
pub use reorderable::{settled_index, ReorderGrab, ReorderableList, SliverReorderableList};
pub use resizable::{ResizablePanel, ResizablePanels, ResizablePanelsState, ResizablePanelsTheme};
pub use responsive::{responsive, Responsive};
pub use restoration::{restoration_scope, RestorableValue, Restoration, RestorationBucket};
pub use richtext::RichText;
pub use rollingdigits::{RollingDigits, RollingDigitsTheme};
pub use rotatedbox::RotatedBox;
pub use router::{
    GoRoute, GoRouter, GoRouterState, NavigationShell, PopResult, RouteChange, RouteChangeKind,
    Routes, ShellBack, ShellBranch,
};
pub use rowcolumn::{Column, MainAxisSize, Row, VerticalDirection};
pub use rowkeys::{ClickModifiers, ModifiedClick, RowKey, RowKeyAnswer, RowKeyHandler, RowTarget};
pub use runtime::{
    spring_ease, spring_step, Anim, Edit, Runtime, ScrollBallistic, ScrollState, ScrollbarFade,
    SelectionHandle, ToolbarMark, TransformValues, ValueAnim, SPRING_SUBSTEP,
};
pub use safearea::SafeArea;
pub use scaffold::{
    fab_button, FabGeometry, FabLocation, FabLocator, NavPlacement, Scaffold,
    MINI_FAB_OFFSET_ADJUSTMENT,
};
pub use scaffoldinfo::{ScaffoldGuard, ScaffoldInfo, ScaffoldScope};
pub use scoped::{Model, Scoped, ScopedValue};
pub use scroll::{Axis, SingleChildScrollView};
pub use scrollbehavior::{ScrollBehavior, ScrollBehaviorGuard, ScrollConfiguration};
pub use scrollnotification::{
    ScrollDirection, ScrollListen, ScrollNotification, ScrollNotificationListener, ScrollPhase,
    ScrollPhaseState,
};
pub use scrolloverlay::{OverlayBuilder, ScrollOverlay};
pub use scrollposition::{ScrollPosition, ScrollTarget, ScrollTo};
pub use searchbar::{SearchBar, SEARCH_BAR_HEIGHT, SEARCH_BAR_MAX_WIDTH, SEARCH_BAR_MIN_WIDTH};
pub use searchview::{
    SearchAnchor, SEARCH_VIEW_FULL_SCREEN_HEADER, SEARCH_VIEW_MIN_HEIGHT, SEARCH_VIEW_MIN_WIDTH,
    SEARCH_VIEW_RADIUS,
};
pub use segmented::{
    SegmentedButton, SEGMENTED_BORDER_WIDTH, SEGMENTED_HEIGHT, SEGMENTED_ICON_GAP,
    SEGMENTED_ICON_SIZE, SEGMENTED_PADDING,
};
pub use selectiontoolbar::{EditAction, ToolbarContext, ToolbarItem};
pub use semantics::{Description, Semantics};
/// The JSON the preferences are kept as, for the platform layer's storages.
#[doc(hidden)]
pub use serde_json as __serde_json;
pub use shaderview::AnimatedShader;
pub use shapes::{
    CornerRounding, MaterialShapes, Morph, MorphingShape, RoundedPolygon, MORPH_POINTS,
};
pub use sheet::{
    sheet_takes_release, split_sheet_drag, DraggableScrollableSheet, SheetArea, SheetSpec,
    SheetState, SheetTo, SnapSimulation, SHEET_SNAP_MIN_SPEED,
};
pub use shortcuts::{
    default_editing_shortcuts, ActionListener, Actions, CallbackShortcuts, FocusableActionDetector,
    Intent, KeyEventHandler, KeyStroke, KeyboardListener, ShortcutKey, Shortcuts,
};
pub use sidebar::{
    Sidebar, SidebarItem, SidebarTheme, SIDEBAR_BREAKPOINT, SIDEBAR_COLLAPSED_WIDTH,
    SIDEBAR_EXPANDED_WIDTH,
};
pub use skeleton::Skeleton;
pub use slider::{RangeSlider, ShowValueIndicator, Slider, SliderInteraction};
pub use slidershape::{
    DropSliderValueIndicatorShape, NoSliderShape, RectangularSliderValueIndicatorShape,
    RoundSliderOverlayShape, RoundSliderThumbShape, RoundSliderTickMarkShape,
    RoundedRectRangeSliderTrackShape, RoundedRectSliderTrackShape, SliderOverlayShape, SliderPaint,
    SliderPalette, SliderShape, SliderThumb, SliderThumbShape, SliderTickMarkShape,
    SliderTrackShape, SliderValueIndicatorShape,
};
pub use sliver::{
    CustomScrollView, FlexibleSpaceBar, FlexibleSpaceState, Sliver, SliverAppBar,
    SliverFillRemaining, SliverGrid, SliverHeaderState, SliverList, SliverPadding,
    SliverPersistentHeader, SliverToBoxAdapter, DEFAULT_CACHE_EXTENT,
};
pub use sliverfx::{
    SliverAnimatedOpacity, SliverFadeTransition, SliverFillViewport, SliverIgnorePointer,
    SliverOffstage, SliverOpacity, SliverPrototypeExtentList, SliverSafeArea, SliverVisibility,
};
pub use slivergroup::{
    DecoratedSliver, SliverConstrainedCrossAxis, SliverCrossAxisExpanded, SliverCrossAxisGroup,
    SliverMainAxisGroup,
};
pub use spacer::Spacer;
pub use sparkline::{Sparkline, SparklineTheme, SPARKLINE_HEIGHT};
pub use spinner::CircularProgressIndicator;
pub use stack::{Clip, IndexedStack, Stack, StackFit};
pub use stepform::{
    FormStep, StepForm, StepFormState, StepFormStrings, StepFormTheme, StepProgress,
};
pub use stepper::Stepper;
pub use steps::Steps;
pub use sticky::StickyHeader;
pub use stretch::{OverscrollStretch, ScrollStretch};
pub use subtreemodes::{HeroMode, SubtreeModes, TooltipVisibility};
#[cfg(feature = "svg")]
pub use svg::SvgPicture;
pub use swipeactions::{
    SwipeAction, SwipeActions, SwipeActionsTheme, SWIPE_ACTION_WIDTH, SWIPE_FULL_THRESHOLD,
    SWIPE_ROW_HEIGHT,
};
pub use switch::Switch;
pub use switcher::AnimatedSwitcher;
pub use system_ui::{
    AnnotatedRegion, ContentSensitivity, DeviceOrientation, DeviceOrientations,
    PreferredOrientations, SensitiveContent, SystemBars, SystemUiOverlayStyle,
};
pub use table::Table;
pub use tablelayout::{
    TableCell, TableCellVerticalAlignment, TableColumnWidth, TableLayout, TableRow,
};
pub use tabs::{
    TabAlignment, TabBar, TabBarVariant, TabItem, TAB_DIVIDER_HEIGHT, TAB_HEIGHT, TAB_ICON_GAP,
    TAB_ICON_HEIGHT, TAB_ICON_SIZE, TAB_INDICATOR_PRIMARY, TAB_INDICATOR_SECONDARY,
    TAB_LABEL_PADDING, TAB_START_OFFSET,
};
pub use text::{Text, TextHeightBehavior};
pub use textinput::word_bounds;
pub use textinput::{
    FloatingLabelAlignment, FloatingLabelBehavior, TextField, TextFieldStyle, TextFieldVariant,
    FIELD_BORDER_WIDTH, FIELD_DENSE_OUTLINED_PADDING_BOTTOM, FIELD_DENSE_OUTLINED_PADDING_TOP,
    FIELD_DENSE_PADDING_Y, FIELD_DISABLED_OPACITY, FIELD_FOCUSED_BORDER_WIDTH, FIELD_GAP,
    FIELD_ICON_SIZE, FIELD_LABEL_SCALE, FIELD_NOTCH_GAP, FIELD_OUTLINED_PADDING_BOTTOM,
    FIELD_OUTLINED_PADDING_TOP, FIELD_PADDING_X, FIELD_PADDING_Y, FIELD_RADIUS, FIELD_SUB_SIZE,
    FIELD_TEXT_SIZE, MAX_SPELL_SUGGESTIONS, MISSPELLED_COLOR,
};
pub use textservices::{
    misspelled_word_at, misspelled_words, process_text_actions, set_process_text_actions,
    set_spell_check_results, spell_check_results, SpellCheckResults, SpellCheckSpan,
};
pub use texture::Texture;
pub use theme::{
    ColorScheme, TapTarget, TextTheme, Theme, ThemeMode, MIN_TAP_TARGET, SHRUNK_TAP_TARGET,
};
pub use themebuilder::ThemeBuilder;
pub use themed::Themed;
pub use themeextension::{ThemeExtension, ThemeExtensions};
pub use timeline::Timeline;
pub use timepicker::{Endpoint, TimeField, TimePicker, TimeRange};
pub use timepickerdialog::{
    TimeDialMode, TimePickerDialog, TimePickerEvent, TimePickerMode, TimePickerModel,
    TimePickerOutcome, TIME_PICKER_DIAL_SIZE, TIME_PICKER_INSET_PADDING, TIME_PICKER_WIDTH,
};
pub use titlebar::{CaptionButton, TitleBar, TitleBarRole, WindowMenuBar};
pub use toast::{SnackBar, SnackBarBehavior, SnackBarKind, SnackBarQueue};
pub use toasthost::{ScaffoldMessenger, SnackBarPosition};
pub use togglebuttons::{
    ToggleAxis, ToggleButtons, TOGGLE_BUTTONS_BORDER_WIDTH, TOGGLE_BUTTON_MIN_SIZE,
};
pub use tooltip::{
    Tooltip, TooltipTiming, TooltipTriggerMode, TOOLTIP_EXIT_DURATION, TOOLTIP_SHOW_DURATION,
    TOOLTIP_WAIT_DURATION,
};
pub use transform::{FractionalTranslation, Transform};
pub use transitions::{
    eased, DecoratedBoxTransition, DecorationPosition, DefaultTextStyleTransition, FadeTransition,
    ScaleTransition, SizeTransition, SlideFrom, SlideTransition,
};
pub use tree::{SliverTree, Tree};
pub use twodimensional::{TwoDimensionalScrollView, VirtualGrid};
pub use twopane::TwoPane;
pub use ui::{
    build_deferred, build_ui, build_ui_inspected, collect_ids, find_by_key, find_path,
    find_sheet_by_key, find_widget, focus_changes, reorder_siblings, reorderable_owners,
    subtree_ids, FocusDirection, Focusable, KeepVisible, KeyHeard, RowKeyOutcome, RowSlot,
    ScaleTarget, Scrollable, Scrollbar, ScrollbarTiming, Ui,
};
pub use undo::{EditKind, EditSnapshot, UndoHistory, RUN_PAUSE};
pub use visualdensity::VisualDensity;
pub use wavy::{
    wavy_amplitude, CircularWavyProgressIndicator, LinearWavyProgressIndicator, WavyProgressTheme,
    WavySliderTrackShape,
};
#[cfg(feature = "webview")]
pub use webview::{
    handle_web_view_global_event, take_web_view_calls, web_view_cookies_cleared, web_view_wire,
    web_views_available, CookiesCleared, HttpResponseError, JavaScriptMessage, JavaScriptMode,
    JavaScriptResult, NavigationDecision, NavigationDelegate, NavigationRequest, UrlChange,
    WeakWebViewController, WebMethod, WebRequest, WebResourceError, WebResourceErrorType,
    WebViewController, WebViewCookie, WebViewCookieManager, WebViewError, WebViewWidget,
    WEB_VIEW_DEFAULT_HEIGHT, WEB_VIEW_TYPE,
};
pub use wheel::{ListWheel, RowOnWheel, WheelGeometry};
pub use wheelpicker::{
    WheelColumn, WheelPicker, WheelPickerTheme, WHEEL_ITEM_EXTENT, WHEEL_VISIBLE_ROWS,
};
pub use widget::{
    CellFn, DragMode, DragTrack, FillAxes, FilterContext, ReorderAxis, ThumbDrag, Widget,
};
pub use widgetstate::{StateFilter, WidgetState, WidgetStateProperty, WidgetStates};
// **Every** one of them, and not only the ones a doc link happened to need. A theme
// struct that is `pub` inside a private module is public and unreachable: callers can
// still set `theme.widgets.button.background`, because the field's type is inferred, but
// they cannot name the type — so `AppBar::icon_theme` took an `IconTheme` no caller
// could build from milestone 396 until now. A property that ships unusable is a property
// that did not ship.
/// The text magnifier shown while a selection handle is dragged (milestone 910).
pub use magnifier::{
    paint_magnifier, place_magnifier, MagnifierPlacement, MagnifierStyle, MagnifierTarget,
    MagnifierTheme,
};
pub use widgettheme::resolve_shape;
pub use widgettheme::{
    AppBarTheme, BadgeTheme, ButtonTheme, CaptionButtonsTheme, CardTheme, CheckboxTheme, ChipTheme,
    DefaultTextStyle, DividerTheme, DrawerTheme, DropdownTheme, ExpansionPanelListTheme,
    GridTileBarTheme, IconButtonTheme, IconTheme, InkTheme, MenuBarTheme, MenuTheme,
    PageSelectorTheme, RadioTheme, SegmentedTheme, SliderTheme, SwitchTheme, TabBarTheme,
    TableTheme, TextFieldTheme, TextSelectionTheme, TimePickerTheme, TitleBarTheme,
    ToggleButtonsTheme, WidgetThemes,
};

// Convenience re-exports for callers.
#[doc(hidden)]
pub use frus_core::__set_detected_target_platform;
/// How fast animated time runs, for slowing every animation down while debugging it.
pub use frus_core::{
    animation_speed, dilate_frame_time, set_animation_speed, MAX_ANIMATION_SPEED,
    MIN_ANIMATION_SPEED,
};
pub use frus_core::{
    debug_default_target_platform_override, default_target_platform, keyboard_platform,
    set_debug_default_target_platform_override, Platform, TargetPlatform, IS_WEB,
};
/// Installing the reader's font size for a whole frame — see
/// [`frus_core::install_text_scale`]. Re-exported for the shell, which has to hold it
/// across the build, the layout **and** the paint.
pub use frus_core::{install_text_scale, TextScaleGuard};
pub use frus_core::{
    Affine, Alignment, AlignmentDirectional, AlignmentGeometry, Backdrop, BlendMode, Border,
    BorderRadius, BoxDecoration, BoxFit, BoxShadow, ClipShape, Color, ColorFilter, Colors,
    FilterQuality, FontFamily, FontWeight, FractionalMask, ImageData, ImageFilter, ImageHandle,
    Insets, InsetsDirectional, InsetsGeometry, LinearGradient, MaterialColor, Orientation, Path,
    PathVerb, Point, Primitive, Rect, Role, Scene, SemanticsProperties, SemanticsScroll, Size,
    SizeClass, StrokeCap, TextAffinity, TextAlign, TextDecoration, TextDirection, TextOverflow,
    TextPosition, TextSpan, TextStyle, Toggled, WindowInsets,
};
/// The shared animation layer — physics, curves, driver — see
/// [`frus_core::animation`]. Re-exported here so applications can reach it through
/// `frus_widgets` without depending on `frus-core` directly.
pub use frus_core::{
    AnimationController, ClampedSimulation, Curve, FrictionSimulation, Lerp, Simulation,
    SpringDescription, SpringSimulation, Tolerance, Tween, Velocity, VelocityEstimate,
    VelocityStrategy, VelocityTracker, BOUNCING_FLING_WEIGHTS, DESKTOP_FLING_WEIGHTS,
};
/// Device profiles: what a phone or a tablet looks like to an application, for a desktop
/// window to stand in for it — see [`frus_core::DeviceProfile`].
pub use frus_core::{ButtonEdge, Cutout, DeviceFrame, DeviceInsets, DeviceProfile, SideButton};
// `frus_core::Status`, an animation's progress, is renamed so it does not shadow the
// interaction `Status`, which is paint state: hover, press, focus and so on.
pub use frus_core::Status as AnimationStatus;
/// The image stores, for an application that loads its own pictures or sizes the cache.
pub use frus_core::{
    advance_image_frame, cached, cached_at, clear_fetched_images, decoded_at, fetched, fetched_at,
    forget_cached_images, forget_fetched_image, forget_fetched_images, image_cache_budget,
    image_cache_bytes, image_interest, image_landings, image_seen, image_wanted, loaded_at,
    set_image_cache_budget, trim_image_caches, DecodeSize, Fetched, ImageInterest,
    DEFAULT_IMAGE_CACHE_BYTES, IMAGE_FETCH_CANCELLED,
};
/// A picture painted as a background, and the reference's fitting.
pub use frus_core::{
    apply_box_fit, DecorationImage, FittedSizes, ImagePiece, ImageRepeat, MAX_IMAGE_TILES,
};
/// Memory pressure (milestone 840): how much to give back, and what the decoded pictures cost.
pub use frus_core::{decoded_image_bytes, image_decodes, ImageDecodes, TrimLevel};
/// What a decoration is made of — its shape, its sides, its border's two forms, its
/// shadows' blur — and the shapes a border can take.
pub use frus_core::{
    paint_elevation, BlurStyle, BorderDirectional, BorderRadiusDirectional, BorderSide, BoxBorder,
    BoxShape, ShapeBorder,
};
/// External textures (milestone 793): what a producer feeds and a [`Texture`] shows.
pub use frus_core::{
    textures, ExternalTexture, FrameInfo, FrameOrientation, FramePlane, HardwareBuffer,
    PixelFormat, TextureError, TextureFrame, TextureId, TextureRegistry, TextureStats,
    YuvColorSpace, YuvPlane, MAX_TEXTURE_SIDE,
};
/// The rest of the animation layer: tweens chained and curved, the scroll simulations and
/// their constants.
pub use frus_core::{
    Animatable, Animation, BouncingScrollSimulation, ClampingScrollSimulation, Curved,
    PolynomialFit, TweenSequence, BOUNCING_DRAG, CLAMPING_FRICTION, MAX_SPRING_TRANSFER_VELOCITY,
};
/// What a layer does at compositing, for painting a scene by hand.
pub use frus_core::{
    FillRule, GradientRamp, LayerFilter, LayerTile, LayerTransform, MaskShader, PathGradient,
    RampShape, Stroke, TextBlock,
};
/// The three gradients and how they tile.
pub use frus_core::{Gradient, RadialGradient, SweepGradient, TileMode};
// `frus_core::ShaderMask`, a layer's mask, is renamed so it does not shadow the
// `ShaderMask` widget.
pub use frus_core::ShaderMask as LayerShaderMask;
/// Colour science: the tone-based space the schemes are made in, and the surface tint.
pub use frus_core::{surface_tint_opacity, Hct, TonalPalette};
/// OpenType features, variable font axes and the language of a run of text (milestone 784).
pub use frus_core::{FontTag, TextShaping};
/// Type as the renderer receives it, and the framework's defaults.
pub use frus_core::{ResolvedTextStyle, TextRun, DEFAULT_LINE_HEIGHT, DEFAULT_TEXT_SIZE};

/// The image stores and the two things a host has to name: a decoder is chosen by the
/// `images` feature, and the **fetcher** is registered by whoever has a network. See
/// [`Image::network`].
pub use frus_core::{image_fetcher, set_image_fetcher, ImageFetcher};
pub use frus_layout::{
    Align, AlignContent, Dimension, FlexDirection, Justify, MeasureFn, Overflowing, Side,
    Style as LayoutStyle,
};
pub use remote::images_in_flight;
