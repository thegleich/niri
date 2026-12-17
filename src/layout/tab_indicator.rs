use std::cell::RefCell;
use std::iter::zip;
use std::mem;
use std::time::Duration;

use niri_config::{CornerRadius, Gradient, GradientRelativeTo, TabIndicatorPosition};
use smithay::backend::renderer::element::Kind;
use smithay::utils::{Logical, Point, Rectangle, Size};

use super::tile::Tile;
use super::LayoutElement;
use crate::animation::{Animation, Clock};
use crate::niri_render_elements;
use crate::render_helpers::border::BorderRenderElement;
use crate::render_helpers::primary_gpu_texture::PrimaryGpuTextureRenderElement;
use crate::render_helpers::renderer::NiriRenderer;
use crate::render_helpers::texture::TextureRenderElement;
use crate::render_helpers::RenderCtx;
use crate::ui::title::TitleTexture;
use crate::utils::{
    floor_logical_in_physical_max1, round_logical_in_physical, round_logical_in_physical_max1,
};

const TITLES_DURATION: Duration = Duration::from_millis(1200);
const TITLE_LIST_MARGIN: f64 = 12.;
const TITLE_ROW_MAX_WIDTH: f64 = 640.;
const TITLE_ROW_MAX_HEIGHT: f64 = 36.;
const TITLE_ROW_GAP: f64 = 2.;
const TITLE_PADDING: f64 = 10.;

#[derive(Debug)]
pub struct TabIndicator {
    shader_locs: Vec<Point<f64, Logical>>,
    shaders: Vec<BorderRenderElement>,
    titles_until: Option<Duration>,
    title_rects: Vec<Rectangle<f64, Logical>>,
    title_shaders: Vec<BorderRenderElement>,
    titles: Vec<RefCell<TitleTexture>>,
    open_anim: Option<Animation>,
    config: niri_config::TabIndicator,
}

#[derive(Debug)]
pub struct TabInfo {
    /// Gradient for the tab indicator.
    pub gradient: Gradient,
    /// Tab geometry in the same coordinate system as the area.
    pub geometry: Rectangle<f64, Logical>,
}

niri_render_elements! {
    TabIndicatorRenderElement => {
        Gradient = BorderRenderElement,
        Title = PrimaryGpuTextureRenderElement,
    }
}

impl TabIndicator {
    pub fn new(config: niri_config::TabIndicator) -> Self {
        Self {
            shader_locs: Vec::new(),
            shaders: Vec::new(),
            titles_until: None,
            title_rects: Vec::new(),
            title_shaders: Vec::new(),
            titles: Vec::new(),
            open_anim: None,
            config,
        }
    }

    pub fn update_config(&mut self, config: niri_config::TabIndicator) {
        if config.off || !config.show_titles_on_switch {
            self.titles_until = None;
        }
        self.config = config;
    }

    pub fn update_shaders(&mut self) {
        for elem in self.shaders.iter_mut().chain(&mut self.title_shaders) {
            elem.damage_all();
        }
    }

    pub fn show_titles(&mut self, clock: &Clock) {
        if self.config.show_titles_on_switch && !self.config.off {
            self.titles_until = Some(clock.now_unadjusted() + TITLES_DURATION);
        }
    }

    pub fn titles_visible(&self) -> bool {
        self.titles_until.is_some()
    }

    pub fn advance_animations(&mut self, clock: &Clock) {
        if self
            .titles_until
            .is_some_and(|end| clock.now_unadjusted() >= end)
        {
            self.titles_until = None;
        }
        if let Some(anim) = &mut self.open_anim {
            if anim.is_done() {
                self.open_anim = None;
            }
        }
    }

    pub fn are_animations_ongoing(&self) -> bool {
        self.open_anim.is_some()
    }

    pub fn start_open_animation(&mut self, clock: Clock, config: niri_config::Animation) {
        self.open_anim = Some(Animation::new(clock, 0., 1., 0., config));
    }

    fn tab_rects(
        &self,
        area: Rectangle<f64, Logical>,
        count: usize,
        scale: f64,
    ) -> impl Iterator<Item = Rectangle<f64, Logical>> {
        let round = |logical: f64| round_logical_in_physical(scale, logical);
        let round_max1 = |logical: f64| round_logical_in_physical_max1(scale, logical);

        let progress = self.open_anim.as_ref().map_or(1., |a| a.value().max(0.));

        let width = round_max1(self.config.width);
        let gap = self.config.gap;
        let gap = round_max1(gap.abs()).copysign(gap);
        let gaps_between = round_max1(self.config.gaps_between_tabs);

        let position = self.config.position;
        let side = match position {
            TabIndicatorPosition::Left | TabIndicatorPosition::Right => area.size.h,
            TabIndicatorPosition::Top | TabIndicatorPosition::Bottom => area.size.w,
        };
        let total_prop = self.config.length.total_proportion.unwrap_or(0.5);
        let min_length = round(side * total_prop.clamp(0., 2.));

        // Compute px_per_tab before applying the animation to gaps_between in order to avoid it
        // growing and shrinking over the duration of the animation.
        let pixel = 1. / scale;
        let shortest_length = count as f64 * (pixel + gaps_between) - gaps_between;
        let length = f64::max(min_length, shortest_length);
        let px_per_tab = (length + gaps_between) / count as f64 - gaps_between;

        let px_per_tab = px_per_tab * progress;
        let gaps_between = round(self.config.gaps_between_tabs * progress);

        let length = count as f64 * (px_per_tab + gaps_between) - gaps_between;
        let px_per_tab = floor_logical_in_physical_max1(scale, px_per_tab);
        let floored_length = count as f64 * (px_per_tab + gaps_between) - gaps_between;
        let mut ones_left = ((length - floored_length) / pixel).round() as usize;

        let mut shader_loc = Point::from((-gap - width, round((side - length) / 2.)));
        match position {
            TabIndicatorPosition::Left => (),
            TabIndicatorPosition::Right => shader_loc.x = area.size.w + gap,
            TabIndicatorPosition::Top => mem::swap(&mut shader_loc.x, &mut shader_loc.y),
            TabIndicatorPosition::Bottom => {
                shader_loc.x = shader_loc.y;
                shader_loc.y = area.size.h + gap;
            }
        }
        shader_loc += area.loc;

        (0..count).map(move |_| {
            let mut px_per_tab = px_per_tab;
            if ones_left > 0 {
                ones_left -= 1;
                px_per_tab += pixel;
            }

            let loc = shader_loc;

            match position {
                TabIndicatorPosition::Left | TabIndicatorPosition::Right => {
                    shader_loc.y += px_per_tab + gaps_between
                }
                TabIndicatorPosition::Top | TabIndicatorPosition::Bottom => {
                    shader_loc.x += px_per_tab + gaps_between
                }
            }

            let size = match position {
                TabIndicatorPosition::Left | TabIndicatorPosition::Right => {
                    Size::from((width, px_per_tab))
                }
                TabIndicatorPosition::Top | TabIndicatorPosition::Bottom => {
                    Size::from((px_per_tab, width))
                }
            };

            Rectangle::new(loc, size)
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_render_elements(
        &mut self,
        enabled: bool,
        titles_enabled: bool,
        // Geometry of the tabs area.
        area: Rectangle<f64, Logical>,
        // View rect relative to the tabs area.
        area_view_rect: Rectangle<f64, Logical>,
        // Tab count, should match the tabs iterator length.
        tab_count: usize,
        tabs: impl Iterator<Item = TabInfo>,
        is_active: bool,
        scale: f64,
    ) {
        let count = tab_count;
        if !titles_enabled || count < 2 {
            self.titles_until = None;
        }
        let tabs: Vec<_> = tabs.collect();
        let radius = self.config.corner_radius as f32;

        if !enabled || self.config.off || (self.config.hide_when_single_tab && count == 1) {
            self.shader_locs.clear();
            self.shaders.clear();
        } else {
            self.shaders.resize_with(count, Default::default);
            self.shader_locs.resize_with(count, Default::default);

            let position = self.config.position;
            let shared_rounded_corners = self.config.gaps_between_tabs == 0.;
            let rects: Vec<_> = self.tab_rects(area, count, scale).collect();
            for (idx, ((shader, loc), (tab, rect))) in zip(
                zip(&mut self.shaders, &mut self.shader_locs),
                zip(&tabs, rects),
            )
            .enumerate()
            {
                *loc = rect.loc;
                let radius = if shared_rounded_corners && count > 1 {
                    shared_tab_radius(position, radius, idx, count)
                } else {
                    // Separate tabs, or the only tab.
                    CornerRadius::from(radius)
                };
                update_shader(shader, tab, rect, radius, area_view_rect, is_active, scale);
            }
        }

        // Lay the temporary list over the visible part of the column, without
        // changing the space reserved for the normal tab indicator.
        let overlay = self
            .titles_visible()
            .then(|| area.intersection(area_view_rect))
            .flatten();
        let Some(view) = overlay else {
            self.title_rects.clear();
            self.title_shaders.clear();
            return;
        };

        self.titles.resize_with(count, Default::default);
        self.title_shaders.resize_with(count, Default::default);
        self.title_rects.clear();

        let round = |logical: f64| round_logical_in_physical(scale, logical);
        let width = (view.size.w - 2. * TITLE_LIST_MARGIN).clamp(1., TITLE_ROW_MAX_WIDTH);
        let step = (view.size.h / count as f64).min(TITLE_ROW_MAX_HEIGHT);
        let x = view.loc.x + (view.size.w - width) / 2.;
        let top = view.loc.y + (view.size.h - step * count as f64) / 2.;
        for (idx, (shader, tab)) in zip(&mut self.title_shaders, &tabs).enumerate() {
            let rect = Rectangle::new(
                Point::from((round(x), round(top + step * idx as f64))),
                Size::from((round(width), round((step - TITLE_ROW_GAP).max(1.)))),
            );
            let radius = CornerRadius::from(radius);
            update_shader(shader, tab, rect, radius, area_view_rect, is_active, scale);
            self.title_rects.push(rect);
        }
    }

    pub fn hit(
        &self,
        area: Rectangle<f64, Logical>,
        tab_count: usize,
        scale: f64,
        point: Point<f64, Logical>,
    ) -> Option<usize> {
        if self.config.off {
            return None;
        }

        let count = tab_count;
        if self.config.hide_when_single_tab && count == 1 {
            return None;
        }

        self.tab_rects(area, count, scale)
            .enumerate()
            .find_map(|(idx, rect)| rect.contains(point).then_some(idx))
    }

    pub fn render<W: LayoutElement>(
        &self,
        ctx: RenderCtx<impl NiriRenderer>,
        pos: Point<f64, Logical>,
        tiles: &[Tile<W>],
        push: &mut dyn FnMut(TabIndicatorRenderElement),
    ) {
        let has_border_shader = BorderRenderElement::has_shader(ctx.renderer);
        if !has_border_shader {
            return;
        }

        for ((cache, rect), tile) in zip(zip(&self.titles, &self.title_rects), tiles) {
            let window = tile.window();
            if ctx.target.should_block_out(window.rules().block_out_from)
                || rect.size.w <= 2. * TITLE_PADDING
            {
                continue;
            }
            let Some(title) = window.tab_title() else {
                continue;
            };
            let scale = tile.scale();
            let width = ((rect.size.w - 2. * TITLE_PADDING) * scale).floor() as i32;
            let Some(texture) =
                cache
                    .borrow_mut()
                    .get(ctx.renderer.as_gles_renderer(), &title, scale, Some(width))
            else {
                continue;
            };
            let height = texture.logical_size().h;
            if height > rect.size.h {
                continue;
            }
            let loc = pos + rect.loc + Point::from((TITLE_PADDING, (rect.size.h - height) / 2.));
            let loc = loc.to_physical_precise_round(scale).to_logical(scale);
            let elem = TextureRenderElement::from_texture_buffer(
                texture,
                loc,
                1.,
                None,
                None,
                Kind::Unspecified,
            );
            push(PrimaryGpuTextureRenderElement(elem).into());
        }

        for (shader, rect) in zip(&self.title_shaders, &self.title_rects) {
            let elem = shader.clone().with_location(pos + rect.loc);
            push(TabIndicatorRenderElement::from(elem));
        }

        for (shader, loc) in zip(&self.shaders, &self.shader_locs) {
            let elem = shader.clone().with_location(pos + *loc);
            push(TabIndicatorRenderElement::from(elem));
        }
    }

    /// Extra size occupied by the tab indicator.
    pub fn extra_size(&self, tab_count: usize, scale: f64) -> Size<f64, Logical> {
        if self.config.off
            || !self.config.place_within_column
            || (self.config.hide_when_single_tab && tab_count == 1)
        {
            return Size::from((0., 0.));
        }

        let round = |logical: f64| round_logical_in_physical(scale, logical);
        let width = round(self.config.width);
        let gap = round(self.config.gap);

        // No, I am *not* falling into the rabbit hole of "what if the tab indicator is wide enough
        // that it peeks from the other side of the window".
        let size = f64::max(0., width + gap);

        match self.config.position {
            TabIndicatorPosition::Left | TabIndicatorPosition::Right => Size::from((size, 0.)),
            TabIndicatorPosition::Top | TabIndicatorPosition::Bottom => Size::from((0., size)),
        }
    }

    /// Offset of the tabbed content due to space occupied by the tab indicator.
    pub fn content_offset(&self, tab_count: usize, scale: f64) -> Point<f64, Logical> {
        match self.config.position {
            TabIndicatorPosition::Left | TabIndicatorPosition::Top => {
                self.extra_size(tab_count, scale).to_point()
            }
            TabIndicatorPosition::Right | TabIndicatorPosition::Bottom => Point::from((0., 0.)),
        }
    }

    pub fn config(&self) -> niri_config::TabIndicator {
        self.config
    }
}

impl TabInfo {
    pub fn from_tile<W: LayoutElement>(
        tile: &Tile<W>,
        position: Point<f64, Logical>,
        is_active: bool,
        is_urgent: bool,
        config: &niri_config::TabIndicator,
    ) -> Self {
        let rules = tile.window().rules();
        let rule = rules.tab_indicator;

        let gradient_from_rule = || {
            let (color, gradient) = if is_urgent {
                (rule.urgent_color, rule.urgent_gradient)
            } else if is_active {
                (rule.active_color, rule.active_gradient)
            } else {
                (rule.inactive_color, rule.inactive_gradient)
            };
            let color = color.map(Gradient::from);
            gradient.or(color)
        };

        let gradient_from_config = || {
            let (color, gradient) = if is_urgent {
                (config.urgent_color, config.urgent_gradient)
            } else if is_active {
                (config.active_color, config.active_gradient)
            } else {
                (config.inactive_color, config.inactive_gradient)
            };
            let color = color.map(Gradient::from);
            gradient.or(color)
        };

        let gradient_from_border = || {
            // Come up with tab indicator gradient matching the focus ring or the border, whichever
            // one is enabled.
            let focus_ring_config = tile.focus_ring().config();
            let border_config = tile.border().config();
            let config = if focus_ring_config.off {
                border_config
            } else {
                focus_ring_config
            };

            let (color, gradient) = if is_urgent {
                (config.urgent_color, config.urgent_gradient)
            } else if is_active {
                (config.active_color, config.active_gradient)
            } else {
                (config.inactive_color, config.inactive_gradient)
            };
            gradient.unwrap_or_else(|| Gradient::from(color))
        };

        let gradient = gradient_from_rule()
            .or_else(gradient_from_config)
            .unwrap_or_else(gradient_from_border);

        let geometry = Rectangle::new(position, tile.animated_tile_size());

        TabInfo { gradient, geometry }
    }
}

fn shared_tab_radius(
    position: TabIndicatorPosition,
    radius: f32,
    idx: usize,
    count: usize,
) -> CornerRadius {
    if idx == 0 {
        // First tab.
        match position {
            TabIndicatorPosition::Left | TabIndicatorPosition::Right => CornerRadius {
                top_left: radius,
                top_right: radius,
                bottom_right: 0.,
                bottom_left: 0.,
            },
            TabIndicatorPosition::Top | TabIndicatorPosition::Bottom => CornerRadius {
                top_left: radius,
                top_right: 0.,
                bottom_right: 0.,
                bottom_left: radius,
            },
        }
    } else if idx == count - 1 {
        // Last tab.
        match position {
            TabIndicatorPosition::Left | TabIndicatorPosition::Right => CornerRadius {
                top_left: 0.,
                top_right: 0.,
                bottom_right: radius,
                bottom_left: radius,
            },
            TabIndicatorPosition::Top | TabIndicatorPosition::Bottom => CornerRadius {
                top_left: 0.,
                top_right: radius,
                bottom_right: radius,
                bottom_left: 0.,
            },
        }
    } else {
        // Tab in the middle.
        CornerRadius::default()
    }
}

fn update_shader(
    shader: &mut BorderRenderElement,
    tab: &TabInfo,
    rect: Rectangle<f64, Logical>,
    radius: CornerRadius,
    area_view_rect: Rectangle<f64, Logical>,
    is_active: bool,
    scale: f64,
) {
    let mut gradient_area = match tab.gradient.relative_to {
        GradientRelativeTo::Window => tab.geometry,
        GradientRelativeTo::WorkspaceView => area_view_rect,
    };
    gradient_area.loc -= rect.loc;

    let mut color_from = tab.gradient.from;
    let mut color_to = tab.gradient.to;
    if !is_active {
        color_from *= 0.5;
        color_to *= 0.5;
    }

    let radius = radius.fit_to(rect.size.w as f32, rect.size.h as f32);

    shader.update(
        rect.size,
        gradient_area,
        tab.gradient.in_,
        color_from,
        color_to,
        ((tab.gradient.angle as f32) - 90.).to_radians(),
        Rectangle::from_size(rect.size),
        0.,
        radius,
        scale as f32,
        1.,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_titles_restart_timeout_without_resizing() {
        let mut clock = Clock::with_time(Duration::ZERO);
        let mut config = niri_config::TabIndicator {
            place_within_column: true,
            ..Default::default()
        };
        let mut indicator = TabIndicator::new(config);
        indicator.show_titles(&clock);
        assert!(!indicator.titles_visible());

        config.show_titles_on_switch = true;
        indicator.update_config(config);
        let reserved = indicator.extra_size(3, 1.25);
        indicator.show_titles(&clock);
        assert!(indicator.titles_visible());
        assert_eq!(indicator.extra_size(3, 1.25), reserved);

        clock.set_unadjusted(Duration::from_millis(800));
        indicator.show_titles(&clock);
        clock.set_unadjusted(Duration::from_millis(1500));
        indicator.advance_animations(&clock);
        assert!(indicator.titles_visible());
        clock.set_unadjusted(Duration::from_secs(3));
        indicator.advance_animations(&clock);
        assert!(!indicator.titles_visible());
        assert_eq!(indicator.extra_size(3, 1.25), reserved);
    }

    #[test]
    fn tab_titles_keep_indicator_in_place() {
        let clock = Clock::with_time(Duration::ZERO);
        let config = niri_config::TabIndicator {
            show_titles_on_switch: true,
            ..Default::default()
        };
        let mut indicator = TabIndicator::new(config);
        let area = Rectangle::from_size(Size::from((800., 600.)));
        let tabs = || {
            (0..3).map(|_| TabInfo {
                gradient: Gradient::from(niri_config::Color::default()),
                geometry: area,
            })
        };

        indicator.update_render_elements(true, true, area, area, 3, tabs(), true, 1.);
        let locs = indicator.shader_locs.clone();

        indicator.show_titles(&clock);
        indicator.update_render_elements(true, true, area, area, 3, tabs(), true, 1.);
        assert_eq!(indicator.shader_locs, locs);
        assert_eq!(indicator.title_rects.len(), 3);
    }
}
