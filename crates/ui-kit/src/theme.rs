//! Renderer-independent semantic colors and component-state style resolution.

use crate::interaction::{InteractionState, VisualState};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rgba {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub alpha: f32,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self {
        red: 0.0,
        green: 0.0,
        blue: 0.0,
        alpha: 0.0,
    };

    pub const fn from_rgba8(red: u8, green: u8, blue: u8, alpha: u8) -> Self {
        Self {
            red: red as f32 / 255.0,
            green: green as f32 / 255.0,
            blue: blue as f32 / 255.0,
            alpha: alpha as f32 / 255.0,
        }
    }

    pub fn new(red: f32, green: f32, blue: f32, alpha: f32) -> Self {
        assert!([red, green, blue, alpha].into_iter().all(f32::is_finite));
        Self {
            red: red.clamp(0.0, 1.0),
            green: green.clamp(0.0, 1.0),
            blue: blue.clamp(0.0, 1.0),
            alpha: alpha.clamp(0.0, 1.0),
        }
    }

    pub fn with_alpha(self, alpha: f32) -> Self {
        Self::new(self.red, self.green, self.blue, alpha)
    }

    /// Alpha-composites this foreground over an opaque or translucent background.
    pub fn over(self, background: Self) -> Self {
        let alpha = self.alpha + background.alpha * (1.0 - self.alpha);
        if alpha == 0.0 {
            return Self::TRANSPARENT;
        }
        Self::new(
            (self.red * self.alpha + background.red * background.alpha * (1.0 - self.alpha))
                / alpha,
            (self.green * self.alpha + background.green * background.alpha * (1.0 - self.alpha))
                / alpha,
            (self.blue * self.alpha + background.blue * background.alpha * (1.0 - self.alpha))
                / alpha,
            alpha,
        )
    }

    pub fn mix(self, other: Self, amount: f32) -> Self {
        assert!(amount.is_finite());
        let amount = amount.clamp(0.0, 1.0);
        Self::new(
            self.red + (other.red - self.red) * amount,
            self.green + (other.green - self.green) * amount,
            self.blue + (other.blue - self.blue) * amount,
            self.alpha + (other.alpha - self.alpha) * amount,
        )
    }

    pub fn relative_luminance(self) -> f32 {
        fn linear(channel: f32) -> f32 {
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        }
        linear(self.red) * 0.2126 + linear(self.green) * 0.7152 + linear(self.blue) * 0.0722
    }

    pub fn contrast_ratio(self, other: Self) -> f32 {
        let first = self.relative_luminance();
        let second = other.relative_luminance();
        (first.max(second) + 0.05) / (first.min(second) + 0.05)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorToken {
    Canvas,
    Surface,
    SurfaceRaised,
    SurfaceHover,
    SurfacePressed,
    Text,
    TextMuted,
    TextDisabled,
    Border,
    BorderStrong,
    Accent,
    AccentMuted,
    OnAccent,
    FocusRing,
    Danger,
    DangerMuted,
    Warning,
    Success,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeTokens {
    pub canvas: Rgba,
    pub surface: Rgba,
    pub surface_raised: Rgba,
    pub surface_hover: Rgba,
    pub surface_pressed: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
    pub text_disabled: Rgba,
    pub border: Rgba,
    pub border_strong: Rgba,
    pub accent: Rgba,
    pub accent_muted: Rgba,
    pub on_accent: Rgba,
    pub focus_ring: Rgba,
    pub danger: Rgba,
    pub danger_muted: Rgba,
    pub warning: Rgba,
    pub success: Rgba,
}

impl ThemeTokens {
    pub const fn light() -> Self {
        Self {
            canvas: Rgba::from_rgba8(250, 250, 250, 255),
            surface: Rgba::from_rgba8(255, 255, 255, 255),
            surface_raised: Rgba::from_rgba8(255, 255, 255, 255),
            surface_hover: Rgba::from_rgba8(238, 241, 245, 255),
            surface_pressed: Rgba::from_rgba8(220, 226, 234, 255),
            text: Rgba::from_rgba8(28, 31, 36, 255),
            text_muted: Rgba::from_rgba8(91, 99, 112, 255),
            text_disabled: Rgba::from_rgba8(143, 149, 159, 255),
            border: Rgba::from_rgba8(211, 216, 224, 255),
            border_strong: Rgba::from_rgba8(157, 166, 179, 255),
            accent: Rgba::from_rgba8(0, 95, 184, 255),
            accent_muted: Rgba::from_rgba8(214, 234, 252, 255),
            on_accent: Rgba::from_rgba8(255, 255, 255, 255),
            focus_ring: Rgba::from_rgba8(0, 95, 184, 255),
            danger: Rgba::from_rgba8(185, 28, 28, 255),
            danger_muted: Rgba::from_rgba8(254, 226, 226, 255),
            warning: Rgba::from_rgba8(161, 98, 7, 255),
            success: Rgba::from_rgba8(21, 128, 61, 255),
        }
    }

    pub const fn dark() -> Self {
        Self {
            canvas: Rgba::from_rgba8(24, 26, 31, 255),
            surface: Rgba::from_rgba8(31, 34, 40, 255),
            surface_raised: Rgba::from_rgba8(40, 44, 52, 255),
            surface_hover: Rgba::from_rgba8(52, 57, 67, 255),
            surface_pressed: Rgba::from_rgba8(66, 73, 85, 255),
            text: Rgba::from_rgba8(235, 238, 244, 255),
            text_muted: Rgba::from_rgba8(170, 178, 191, 255),
            text_disabled: Rgba::from_rgba8(112, 120, 132, 255),
            border: Rgba::from_rgba8(66, 72, 83, 255),
            border_strong: Rgba::from_rgba8(102, 111, 126, 255),
            accent: Rgba::from_rgba8(75, 156, 242, 255),
            accent_muted: Rgba::from_rgba8(32, 70, 108, 255),
            on_accent: Rgba::from_rgba8(10, 24, 38, 255),
            focus_ring: Rgba::from_rgba8(100, 176, 255, 255),
            danger: Rgba::from_rgba8(248, 113, 113, 255),
            danger_muted: Rgba::from_rgba8(92, 38, 42, 255),
            warning: Rgba::from_rgba8(250, 204, 21, 255),
            success: Rgba::from_rgba8(74, 222, 128, 255),
        }
    }

    pub const fn color(self, token: ColorToken) -> Rgba {
        match token {
            ColorToken::Canvas => self.canvas,
            ColorToken::Surface => self.surface,
            ColorToken::SurfaceRaised => self.surface_raised,
            ColorToken::SurfaceHover => self.surface_hover,
            ColorToken::SurfacePressed => self.surface_pressed,
            ColorToken::Text => self.text,
            ColorToken::TextMuted => self.text_muted,
            ColorToken::TextDisabled => self.text_disabled,
            ColorToken::Border => self.border,
            ColorToken::BorderStrong => self.border_strong,
            ColorToken::Accent => self.accent,
            ColorToken::AccentMuted => self.accent_muted,
            ColorToken::OnAccent => self.on_accent,
            ColorToken::FocusRing => self.focus_ring,
            ColorToken::Danger => self.danger,
            ColorToken::DangerMuted => self.danger_muted,
            ColorToken::Warning => self.warning,
            ColorToken::Success => self.success,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComponentKind {
    Button,
    Input,
    MenuItem,
    ListRow,
    Tab,
    TreeRow,
    ToolbarButton,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StyleState {
    pub visual: VisualState,
    pub focused: bool,
    pub selected: bool,
    pub checked: bool,
    pub invalid: bool,
}

impl Default for StyleState {
    fn default() -> Self {
        Self {
            visual: VisualState::Idle,
            focused: false,
            selected: false,
            checked: false,
            invalid: false,
        }
    }
}

impl From<InteractionState> for StyleState {
    fn from(interaction: InteractionState) -> Self {
        Self {
            visual: interaction.visual_state(),
            focused: interaction.focused,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ComponentStyle {
    pub background: Rgba,
    pub foreground: Rgba,
    pub border: Rgba,
    pub focus_ring: Rgba,
    pub opacity: f32,
}

pub fn resolve_style(
    theme: &ThemeTokens,
    kind: ComponentKind,
    state: StyleState,
) -> ComponentStyle {
    let interactive_row = matches!(
        kind,
        ComponentKind::MenuItem
            | ComponentKind::ListRow
            | ComponentKind::Tab
            | ComponentKind::TreeRow
            | ComponentKind::ToolbarButton
    );
    let mut background = if kind == ComponentKind::Input {
        theme.surface_raised
    } else {
        Rgba::TRANSPARENT
    };
    let mut foreground = theme.text;
    let mut border = if kind == ComponentKind::Input {
        theme.border
    } else {
        Rgba::TRANSPARENT
    };
    let mut opacity = 1.0;

    if state.selected || state.checked {
        background = theme.accent_muted;
    }
    match state.visual {
        VisualState::Disabled => {
            foreground = theme.text_disabled;
            opacity = 0.64;
        }
        VisualState::Loading => {
            foreground = theme.text_muted;
            opacity = 0.78;
        }
        VisualState::Dragging => {
            background = theme.accent_muted;
            border = theme.accent;
            opacity = 0.82;
        }
        VisualState::Pressed => background = theme.surface_pressed,
        VisualState::Hovered => background = theme.surface_hover,
        VisualState::Focused | VisualState::Idle => {}
    }
    if kind == ComponentKind::Button && (state.selected || state.checked) {
        background = theme.accent;
        foreground = theme.on_accent;
    }
    if state.invalid {
        border = theme.danger;
        if interactive_row {
            background = theme.danger_muted;
        }
    }
    ComponentStyle {
        background,
        foreground,
        border,
        focus_ring: if state.focused {
            theme.focus_ring
        } else {
            Rgba::TRANSPARENT
        },
        opacity,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_composition_and_contrast_are_bounded() {
        let white = Rgba::from_rgba8(255, 255, 255, 255);
        let black = Rgba::from_rgba8(0, 0, 0, 255);
        let half_red = Rgba::from_rgba8(255, 0, 0, 128);
        let composed = half_red.over(white);
        assert!(composed.red > 0.99 && composed.green > 0.49 && composed.green < 0.51);
        assert!((white.contrast_ratio(black) - 21.0).abs() < 0.01);
    }

    #[test]
    fn default_light_and_dark_text_have_readable_canvas_contrast() {
        let light = ThemeTokens::light();
        let dark = ThemeTokens::dark();
        assert!(light.text.contrast_ratio(light.canvas) >= 7.0);
        assert!(dark.text.contrast_ratio(dark.canvas) >= 7.0);
    }

    #[test]
    fn focused_hover_keeps_hover_background_and_focus_ring() {
        let theme = ThemeTokens::dark();
        let interaction = InteractionState {
            focused: true,
            hovered: true,
            ..Default::default()
        };
        let style = resolve_style(&theme, ComponentKind::Button, interaction.into());
        assert_eq!(style.background, theme.surface_hover);
        assert_eq!(style.focus_ring, theme.focus_ring);
    }

    #[test]
    fn invalid_selected_row_keeps_error_semantics() {
        let theme = ThemeTokens::light();
        let style = resolve_style(
            &theme,
            ComponentKind::TreeRow,
            StyleState {
                selected: true,
                invalid: true,
                ..Default::default()
            },
        );
        assert_eq!(style.background, theme.danger_muted);
        assert_eq!(style.border, theme.danger);
    }

    #[test]
    fn disabled_state_has_priority_and_reduces_opacity() {
        let theme = ThemeTokens::dark();
        let style = resolve_style(
            &theme,
            ComponentKind::Input,
            StyleState {
                visual: VisualState::Disabled,
                focused: true,
                ..Default::default()
            },
        );
        assert_eq!(style.foreground, theme.text_disabled);
        assert!(style.opacity < 1.0);
        assert_eq!(style.focus_ring, theme.focus_ring);
    }
}
