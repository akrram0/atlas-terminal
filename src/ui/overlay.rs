//! Overlay helpers: backdrop, caption drag spacers, profile picker, and hover marks.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Animation, AnimationExt, AnyElement, ClickEvent, Context, ElementId, FontWeight, IntoElement,
    MouseButton, Rgba, Window, canvas, div, px, relative, rgba,
};

use crate::icons;
use crate::session::Profile;
use crate::theme::Theme;
use crate::view::AtlasView;
use super::animation::{ease_apple_snappy, OVERLAY_IN_MS, OVERLAY_OUT_MS};

pub const HOVER_MARK_CAPSULE_PLUS: u64 = 1;
pub const HOVER_MARK_CAPSULE_CHEVRON: u64 = 2;
pub const HOVER_MARK_WINDOW: u64 = 10; // + window control index

pub fn set_hover_mark(view: &mut AtlasView, mark: u64, hovered: bool, cx: &mut Context<AtlasView>) {
    if hovered {
        if view.hover_mark != Some(mark) {
            view.hover_mark = Some(mark);
            cx.notify();
        }
    } else if view.hover_mark == Some(mark) {
        view.hover_mark = None;
        cx.notify();
    }
}

/// Full-screen click-catcher painted under an overlay panel; fades in with
/// the panel, dims the chrome and dismisses the overlay on any click.
pub fn overlay_backdrop(
    id: usize,
    closing: bool,
    on_click: impl Fn(&mut AtlasView, &mut Window, &mut Context<AtlasView>) + 'static,
    cx: &mut Context<AtlasView>,
) -> AnyElement {
    overlay_backdrop_with_scrim(id, closing, rgba(0x00000059), on_click, cx)
}

/// Full-screen click-catcher with a customizable scrim tint and opacity.
pub fn overlay_backdrop_with_scrim(
    id: usize,
    closing: bool,
    scrim: Rgba,
    on_click: impl Fn(&mut AtlasView, &mut Window, &mut Context<AtlasView>) + 'static,
    cx: &mut Context<AtlasView>,
) -> AnyElement {
    div()
        .id(ElementId::named_usize("overlay-backdrop", id))
        .absolute()
        .inset_0()
        .bg(scrim)
        .on_scroll_wheel(|_event, _window, cx| {
            cx.stop_propagation();
        })
        .on_mouse_down(MouseButton::Left, |_, _, cx| {
            cx.stop_propagation();
        })
        .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
            on_click(view, window, cx);
        }))
        .with_animation(
            ElementId::named_usize("backdrop-anim", id * 2 + closing as usize),
            Animation::new(Duration::from_millis(if closing {
                OVERLAY_OUT_MS
            } else {
                OVERLAY_IN_MS
            }))
            .with_easing(ease_apple_snappy),
            move |el, delta| el.opacity(if closing { 1.0 - delta } else { delta }),
        )
        .into_any_element()
}

/// A flexible spacer in the titlebar that reports its painted bounds to the
/// window subclass as drag-band slot `slot` (see `rounded_corners`).
pub fn caption_spacer(slot: usize) -> impl IntoElement {
    div()
        .id(ElementId::named_usize("caption-spacer", slot))
        .w(relative(1.0))
        .flex_1()
        .h(relative(1.0))
        .min_w(px(0.0))
        .min_h(px(0.0))
        .relative()
        .child(
            canvas(
                move |_bounds, _window, _cx| (),
                move |bounds, _, _window, _cx| {
                    crate::rounded_corners::set_caption_rect(
                        slot,
                        f32::from(bounds.origin.x),
                        f32::from(bounds.origin.y),
                        f32::from(bounds.size.width),
                        f32::from(bounds.size.height),
                    );
                },
            )
            .absolute()
            .inset_0(),
        )
}

/// Unified Launch & Action Menu anchored under the left-side ( + │ ▾ ) capsule.
pub fn profile_menu(
    view: &AtlasView,
    theme: &Theme,
    closing: bool,
    viewport_height: f32,
    cx: &mut Context<AtlasView>,
) -> AnyElement {
    let mut shell_items: Vec<(String, Profile, &'static str)> = Vec::new();
    for s in &view.user_profile.shells {
        let prof = Profile::from_name(&s.id);
        let icon = match s.id.as_str() {
            "pwsh" | "powershell" => icons::POWERSHELL,
            "cmd" => icons::CMD,
            "gitbash" => icons::GIT,
            _ => icons::TERMINAL,
        };
        shell_items.push((s.title.clone(), prof, icon));
    }
    if shell_items.is_empty() {
        shell_items.push(("PowerShell".to_string(), Profile::PowerShell, icons::POWERSHELL));
        shell_items.push(("Command Prompt".to_string(), Profile::Cmd, icons::CMD));
    }

    let mut wsl_items: Vec<(String, Profile, &'static str)> = Vec::new();
    for d in &view.user_profile.wsl_distros {
        let label = format!("{} (WSL)", d.title);
        let prof = Profile::WslDistro(d.name.clone());
        let icon = crate::wsl::icon_for_name(&d.name);
        wsl_items.push((label, prof, icon));
    }

    let mut tool_items: Vec<(String, Profile, &'static str)> = Vec::new();
    for t in &view.user_profile.tools {
        let prof = match t.name.as_str() {
            "agy" | "antigravity" => Profile::Antigravity,
            "opencode" => Profile::OpenCode,
            "claude" => Profile::Claude,
            _ => Profile::CustomTool { name: t.title.clone(), path: t.path.clone() },
        };
        let icon = match t.name.as_str() {
            "agy" | "antigravity" => icons::ANTIGRAVITY_MARK,
            "opencode" => icons::OPENCODE_MARK,
            "claude" => icons::CLAUDE_MARK,
            "fastfetch" => icons::SPARKLE,
            "cargo" => icons::CARGO,
            "pnpm" | "npm" => icons::PACKAGE,
            "lazygit" => icons::GIT,
            _ => icons::TERMINAL,
        };
        tool_items.push((t.title.clone(), prof, icon));
    }

    let mut custom_items: Vec<(String, Profile, &'static str)> = Vec::new();
    for cp in &view.user_profile.custom_profiles {
        let prof = Profile::Custom(cp.clone());
        let icon = match cp.icon.as_str() {
            icons::POWERSHELL => icons::POWERSHELL,
            icons::CMD => icons::CMD,
            icons::GIT => icons::GIT,
            icons::UBUNTU => icons::UBUNTU,
            icons::ARCH => icons::ARCH,
            icons::DEBIAN => icons::DEBIAN,
            icons::KALI => icons::KALI,
            icons::FEDORA => icons::FEDORA,
            icons::ALPINE => icons::ALPINE,
            icons::LINUX => icons::LINUX,
            _ => icons::TERMINAL,
        };
        custom_items.push((cp.title.clone(), prof, icon));
    }

    let item_hover = theme.card_hover;
    let zoomed = crate::rounded_corners::is_zoomed();
    let (menu_top_f32, menu_left_f32) = {
        let is_top_tab_mode = view.app_settings.tab_bar_position == "top";
        let is_sidebar_mode = view.app_settings.tab_bar_position == "sidebar";
        let sidebar_mode = view.sidebar_mode;
        if is_sidebar_mode && sidebar_mode == crate::view::sidebar::SidebarMode::Expanded {
            (38.0, 12.0)
        } else if is_sidebar_mode && sidebar_mode == crate::view::sidebar::SidebarMode::Compact {
            (72.0, 48.0)
        } else if is_top_tab_mode {
            (if zoomed { 52.0 } else { 44.0 }, if zoomed { 18.0 } else { 12.0 })
        } else {
            (34.0, 12.0)
        }
    };
    let max_menu_h = (viewport_height - menu_top_f32 - 12.0).clamp(120.0, 560.0);
    let menu_bg = view.elevated_surface(theme, 0.52);
    let mut menu = div()
        .id(ElementId::named_usize("launch-menu-dropdown", 0))
        .absolute()
        .top(px(menu_top_f32))
        .left(px(menu_left_f32))
        .w(px(256.0))
        .max_h(px(max_menu_h))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .p(px(6.0))
        .gap(px(2.0))
        .rounded(px(10.0))
        .bg(menu_bg)
        .border_1()
        .border_color(theme.elevated_border)
        .shadow_xl();

    let make_header = |title: &'static str| {
        div()
            .flex_none()
            .px(px(8.0))
            .pt(px(6.0))
            .pb(px(2.0))
            .text_size(px(10.0))
            .font_weight(FontWeight::BOLD)
            .text_color(theme.faint_fg)
            .child(title)
    };

    let make_divider = || {
        div()
            .flex_none()
            .h(px(1.0))
            .my(px(3.0))
            .bg(theme.hairline)
    };

    // --- Section 1: Shells & Distros ---
    menu = menu.child(make_header("SHELLS & DISTROS"));

    for (index, (label, profile, icon)) in shell_items.into_iter().enumerate() {
        menu = menu.child(
            div()
                .id(ElementId::named_usize("profile-shell-item", index))
                .flex_none()
                .h(px(32.0))
                .px(px(8.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .hover(move |style| style.bg(item_hover))
                .child(
                    div()
                        .w(px(18.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icons::icon(icon).size(px(15.0)).text_color(theme.chrome_fg)),
                )
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(theme.chrome_fg_active)
                        .child(label),
                )
                .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                    view.new_tab(profile.clone(), cx);
                    view.dismiss_profile(cx);
                    window.focus(&view.focus);
                })),
        );
    }

    if !wsl_items.is_empty() {
        for (index, (label, profile, icon)) in wsl_items.into_iter().enumerate() {
            menu = menu.child(
                div()
                    .id(ElementId::named_usize("profile-wsl-item", index))
                    .flex_none()
                    .h(px(32.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(item_hover))
                    .child(
                        div()
                            .w(px(18.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icon).size(px(15.0)).text_color(theme.chrome_fg)),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(theme.chrome_fg_active)
                            .child(label),
                    )
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        view.new_tab(profile.clone(), cx);
                        view.dismiss_profile(cx);
                        window.focus(&view.focus);
                    })),
            );
        }
    }

    // --- Section 2: AI Agents & Developer Tools ---
    if !tool_items.is_empty() {
        menu = menu.child(make_divider());
        menu = menu.child(make_header("AI & DEV TOOLS"));

        for (index, (label, profile, icon)) in tool_items.into_iter().enumerate() {
            menu = menu.child(
                div()
                    .id(ElementId::named_usize("profile-tool-item", index))
                    .flex_none()
                    .h(px(32.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(item_hover))
                    .child(
                        div()
                            .w(px(18.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icon).size(px(15.0)).text_color(theme.chrome_fg)),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(theme.chrome_fg_active)
                            .child(label),
                    )
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        view.new_tab(profile.clone(), cx);
                        view.dismiss_profile(cx);
                        window.focus(&view.focus);
                    })),
            );
        }
    }

    // --- Section 2b: Custom & Imported Profiles ---
    if !custom_items.is_empty() {
        menu = menu.child(make_divider());
        menu = menu.child(make_header("CUSTOM & IMPORTED"));

        for (index, (label, profile, icon)) in custom_items.into_iter().enumerate() {
            menu = menu.child(
                div()
                    .id(ElementId::named_usize("profile-custom-item", index))
                    .flex_none()
                    .h(px(32.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(item_hover))
                    .child(
                        div()
                            .w(px(18.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icon).size(px(15.0)).text_color(theme.chrome_fg)),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(theme.chrome_fg_active)
                            .child(label),
                    )
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        view.new_tab(profile.clone(), cx);
                        view.dismiss_profile(cx);
                        window.focus(&view.focus);
                    })),
            );
        }
    }

    // --- Section 3: Actions ---
    menu = menu.child(make_divider());
    menu = menu.child(make_header("ACTIONS"));

    // New Window (Ctrl+Shift+N)
    menu = menu.child(
        div()
            .id(ElementId::named_usize("menu-item-new-window", 0))
            .flex_none()
            .h(px(32.0))
            .px(px(8.0))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(move |style| style.bg(item_hover))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(18.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icons::WINDOW_NEW).size(px(15.0)).text_color(theme.chrome_fg)),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(theme.chrome_fg_active)
                            .child("New Window"),
                    ),
            )
            .child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(theme.soft_bg)
                    .text_size(px(10.5))
                    .text_color(theme.faint_fg)
                    .child("Ctrl+Shift+N"),
            )
            .on_click(cx.listener(|view, _: &ClickEvent, _window, cx| {
                view.dismiss_profile(cx);
                view.new_window(cx);
            })),
    );

    // Rescan Environment item
    menu = menu.child(
        div()
            .id(ElementId::named_usize("menu-item-rescan", 0))
            .flex_none()
            .h(px(32.0))
            .px(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(move |style| style.bg(item_hover))
            .child(
                div()
                    .w(px(18.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::RADAR).size(px(15.0)).text_color(theme.chrome_fg)),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(theme.chrome_fg_active)
                    .child("Rescan Environment"),
            )
            .on_click(cx.listener(|view, _: &ClickEvent, _window, cx| {
                view.dismiss_profile(cx);
                view.rescan_environment(cx);
            })),
    );

    // Settings item (Ctrl+,)
    menu = menu.child(
        div()
            .id(ElementId::named_usize("menu-item-settings", 0))
            .flex_none()
            .h(px(32.0))
            .px(px(8.0))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(move |style| style.bg(item_hover))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(18.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icons::SETTINGS).size(px(15.0)).text_color(theme.chrome_fg)),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(theme.chrome_fg_active)
                            .child("Settings"),
                    ),
            )
            .child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(theme.soft_bg)
                    .text_size(px(10.5))
                    .text_color(theme.faint_fg)
                    .child("Ctrl+,"),
            )
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.dismiss_profile(cx);
                view.settings_tab_open = true;
                view.settings_open = true;
                // Keep active settings tab
                window.focus(&view.settings_focus);
                cx.notify();
            })),
    );

    // Check for updates item
    menu = menu.child(
        div()
            .id(ElementId::named_usize("menu-item-updates", 0))
            .flex_none()
            .h(px(32.0))
            .px(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(move |style| style.bg(item_hover))
            .child(
                div()
                    .w(px(18.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icons::icon(icons::CLOUD_DOWNLOAD).size(px(15.0)).text_color(theme.chrome_fg)),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(theme.chrome_fg_active)
                    .child("Check for Updates"),
            )
            .on_click(cx.listener(|view, _: &ClickEvent, _window, cx| {
                view.dismiss_profile(cx);
                view.check_updates_manual(cx);
            })),
    );

    // Command palette item (Ctrl+K)
    menu = menu.child(
        div()
            .id(ElementId::named_usize("menu-item-palette", 0))
            .flex_none()
            .h(px(32.0))
            .px(px(8.0))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(6.0))
            .cursor_pointer()
            .hover(move |style| style.bg(item_hover))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .w(px(18.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icons::icon(icons::SEARCH).size(px(15.0)).text_color(theme.chrome_fg)),
                    )
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(theme.chrome_fg_active)
                            .child("Command Palette"),
                    ),
            )
            .child(
                div()
                    .px(px(6.0))
                    .py(px(2.0))
                    .rounded(px(4.0))
                    .bg(theme.soft_bg)
                    .text_size(px(10.5))
                    .text_color(theme.faint_fg)
                    .child("Ctrl+K"),
            )
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.dismiss_profile(cx);
                view.open_palette(window, cx);
            })),
    );

    menu.with_animation(
        ElementId::named_usize("profile-anim", closing as usize),
        Animation::new(Duration::from_millis(if closing {
            OVERLAY_OUT_MS
        } else {
            OVERLAY_IN_MS
        }))
        .with_easing(ease_apple_snappy),
        move |el, delta| {
            let t = if closing { 1.0 - delta } else { delta };
            el.opacity(t).top(px(menu_top_f32 - 6.0 * (1.0 - t)))
        },
    )
    .into_any_element()
}
