use ely_core::{
    buttons::ButtonVariant,
    primitives::{FocusRing as _, Icon, IconName, Tooltip},
    theme::{ActiveTheme as _, IconSize},
};
use gpui::prelude::FluentBuilder as _;
use gpui::*;

pub(super) fn h_flex() -> Div {
    div().flex().items_center()
}

pub(super) fn v_flex() -> Div {
    div().flex().flex_col()
}

#[derive(Clone, Copy)]
pub(super) struct ButtonStyle {
    color: Hsla,
    foreground: Hsla,
    hover: Hsla,
    active: Hsla,
}

impl ButtonStyle {
    pub(super) fn new(cx: &App) -> Self {
        let colors = &cx.theme().colors;
        Self {
            color: colors.sunken,
            foreground: colors.fg,
            hover: colors.hover,
            active: colors.active,
        }
    }

    pub(super) fn color(mut self, value: Hsla) -> Self {
        self.color = value;
        self
    }

    pub(super) fn foreground(mut self, value: Hsla) -> Self {
        self.foreground = value;
        self
    }

    pub(super) fn hover(mut self, value: Hsla) -> Self {
        self.hover = value;
        self
    }

    pub(super) fn active(mut self, value: Hsla) -> Self {
        self.active = value;
        self
    }
}

type Click = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MouseDown = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(super) struct Button {
    id: ElementId,
    style: StyleRefinement,
    content: Vec<AnyElement>,
    label: Option<SharedString>,
    aria_label: Option<SharedString>,
    icon: Option<IconName>,
    icon_filled: bool,
    tooltip: Option<SharedString>,
    variant: ButtonVariant,
    custom: Option<ButtonStyle>,
    height: Pixels,
    disabled: bool,
    on_click: Option<Click>,
    on_right_mouse_down: Option<MouseDown>,
    menu: Option<ely_core::menus::Menu>,
}

impl Button {
    pub(super) fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            style: StyleRefinement::default(),
            content: Vec::new(),
            label: None,
            aria_label: None,
            icon: None,
            icon_filled: false,
            tooltip: None,
            variant: ButtonVariant::Secondary,
            custom: None,
            height: px(32.),
            disabled: false,
            on_click: None,
            on_right_mouse_down: None,
            menu: None,
        }
    }

    pub(super) fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub(super) fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.aria_label = Some(label.into());
        self
    }

    pub(super) fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    pub(super) fn filled_icon(mut self) -> Self {
        self.icon_filled = true;
        self
    }

    pub(super) fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    pub(super) fn ghost(mut self) -> Self {
        self.variant = ButtonVariant::Ghost;
        self
    }

    pub(super) fn danger(mut self) -> Self {
        self.variant = ButtonVariant::Danger;
        self
    }

    pub(super) fn small(mut self) -> Self {
        self.height = px(24.);
        self
    }

    pub(super) fn large(mut self) -> Self {
        self.height = px(36.);
        self
    }

    pub(super) fn custom(mut self, style: ButtonStyle) -> Self {
        self.custom = Some(style);
        self
    }

    pub(super) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub(super) fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    pub(super) fn on_right_mouse_down(
        mut self,
        handler: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_right_mouse_down = Some(Box::new(handler));
        self
    }

    pub(super) fn menu(mut self, menu: ely_core::menus::Menu) -> Self {
        self.menu = Some(menu);
        self
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for Button {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        self.content.extend(children);
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id.clone();
        let menu = self.menu;
        let colors = &cx.theme().colors;
        let mut style = self.custom.unwrap_or_else(|| ButtonStyle::new(cx));
        if self.custom.is_none() {
            match self.variant {
                ButtonVariant::Ghost => style.color = transparent_black(),
                ButtonVariant::Primary => {
                    style.color = colors.accent;
                    style.hover = colors.accent_hover;
                    style.active = colors.accent_hover;
                    style.foreground = colors.on_accent;
                }
                ButtonVariant::Danger => {
                    style.color = colors.danger;
                    style.hover = colors.danger.opacity(0.85);
                    style.active = colors.danger.opacity(0.75);
                    style.foreground = white();
                }
                _ => {}
            }
        }
        let icon_only = self.icon.is_some() && self.label.is_none() && self.content.is_empty();
        let name = self
            .label
            .clone()
            .or_else(|| self.aria_label.clone())
            .or_else(|| self.tooltip.clone());
        let icon_size = if self.height > px(32.) {
            IconSize::Md
        } else {
            IconSize::Sm
        };
        let icon = self.icon.map(|name| {
            if self.icon_filled && name == IconName::Heart {
                svg()
                    .data(include_bytes!("heart-filled.svg"))
                    .size(cx.theme().icon_size(icon_size))
                    .flex_none()
                    .text_color(style.foreground)
                    .into_any_element()
            } else {
                Icon::new(name)
                    .size(icon_size)
                    .color(style.foreground)
                    .into_any_element()
            }
        });
        let mut button = h_flex()
            .id(self.id)
            .role(Role::Button)
            .justify_center()
            .gap_1()
            .min_w_0()
            .h(self.height)
            .when(icon_only, |button| button.w(self.height))
            .when(!icon_only, |button| button.px_2())
            .bg(style.color)
            .rounded(px(4.))
            .text_color(style.foreground)
            .text_size(if self.height <= px(24.) {
                px(13.)
            } else {
                px(15.)
            })
            .when_some(name, |button, name| button.aria_label(name))
            .when_some(icon, |button, icon| button.child(icon))
            .children(self.label)
            .children(self.content)
            .when_some(self.tooltip, |button, tip| {
                button.tooltip(Tooltip::text(tip))
            })
            .when(self.disabled, |button| {
                button
                    .a11y_synthetic_children(|nodes| nodes.parent_node().set_disabled())
                    .opacity(0.45)
            })
            .when(!self.disabled, |button| {
                button
                    .tab_index(0)
                    .focus_ring(cx)
                    .cursor_pointer()
                    .hover(move |button| button.bg(style.hover))
                    .active(move |button| button.bg(style.active))
                    .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                    .when_some(self.on_click, |button, click| button.on_click(click))
                    .when_some(self.on_right_mouse_down, |button, mouse_down| {
                        button.on_mouse_down(MouseButton::Right, mouse_down)
                    })
            });
        button.style().refine(&self.style);
        if let Some(menu) = menu.filter(|_| !self.disabled) {
            ely_core::menus::menu_under(
                (id, "menu").into(),
                &menu,
                |click| {
                    button
                        .on_click(move |event, window, cx| click(event, window, cx))
                        .into_any_element()
                },
                window,
                cx,
            )
            .into_any_element()
        } else {
            button.into_any_element()
        }
    }
}
