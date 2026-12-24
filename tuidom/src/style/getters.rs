//! Reads of a [`Style`]'s properties, one per property, named after its setter.

use std::time::Duration;

use super::{
    AlignContent, AlignItems, AlignSelf, BackgroundClip, Border, Color, CursorShape, Display,
    EdgeInsets, FlexDirection, FlexGap, FlexWrap, JustifyContent, Length, Overflow, Position,
    ScrollbarCharset, ScrollbarShow, Sides, Style, StyleValue, TextWrap,
};

macro_rules! getters {
    ($($(#[$doc:meta])+ $getter:ident => $field:ident: $value:ty;)+) => {
        impl Style {
            $(
                $(#[$doc])+
                pub fn $getter(&self) -> &StyleValue<$value> {
                    &self.$field
                }
            )+
        }
    };
}

getters! {
    /// The width of the node.
    get_width => width: Length;
    /// The height of the node.
    get_height => height: Length;
    /// The smallest width the node takes.
    get_min_width => min_width: Length;
    /// The smallest height the node takes.
    get_min_height => min_height: Length;
    /// The largest width the node takes.
    get_max_width => max_width: Length;
    /// The largest height the node takes.
    get_max_height => max_height: Length;
    /// The inner spacing.
    get_padding => padding: EdgeInsets;
    /// The outer spacing.
    get_margin => margin: EdgeInsets;
    /// The border charset and drawn sides.
    get_border => border: Border;
    /// The border color.
    get_border_color => border_color: Color;
    /// The sides drawn as a half-block edge.
    get_half_block_edges => half_block_edges: Sides;
    /// The color of a half-block edge's inner half.
    get_half_block_inner_color => half_block_inner_color: Color;
    /// The color of a half-block edge's outer half.
    get_half_block_outer_color => half_block_outer_color: Color;
    /// The display mode.
    get_display => display: Display;
    /// The horizontal overflow behavior.
    get_overflow_x => overflow_x: Overflow;
    /// The vertical overflow behavior.
    get_overflow_y => overflow_y: Overflow;
    /// Whether a scroll offset at the end stays there as content grows.
    get_scroll_follow_end => scroll_follow_end: bool;
    /// Whether a relayout keeps the first child on screen at the same row.
    get_scroll_anchor => scroll_anchor: bool;
    /// When scrollbars are drawn.
    get_scrollbar_show => scrollbar_show: ScrollbarShow;
    /// How long a scrollbar stays fully visible after activity.
    get_scrollbar_hide_delay => scrollbar_hide_delay: Duration;
    /// How long a scrollbar takes to fade out.
    get_scrollbar_fade_duration => scrollbar_fade_duration: Duration;
    /// The characters scrollbars are drawn with.
    get_scrollbar_charset => scrollbar_charset: ScrollbarCharset;
    /// The scrollbar track color.
    get_scrollbar_track_color => scrollbar_track_color: Color;
    /// The scrollbar thumb color.
    get_scrollbar_thumb_color => scrollbar_thumb_color: Color;
    /// The opacity.
    get_opacity => opacity: f64;
    /// The foreground text color.
    get_color => color: Color;
    /// The background color.
    get_background => background: Color;
    /// The main-axis direction of a flex container.
    get_flex_direction => flex_direction: FlexDirection;
    /// The initial main-axis size of a flex item.
    get_flex_basis => flex_basis: Length;
    /// The grow factor of a flex item.
    get_flex_grow => flex_grow: f32;
    /// The shrink factor of a flex item.
    get_flex_shrink => flex_shrink: f32;
    /// Whether flex children wrap onto multiple lines.
    get_flex_wrap => flex_wrap: FlexWrap;
    /// The spacing between flex children and lines.
    get_gap => gap: FlexGap;
    /// The cross-axis alignment override of a flex item.
    get_align_self => align_self: AlignSelf;
    /// The cross-axis alignment of a flex container.
    get_align_items => align_items: AlignItems;
    /// The cross-axis alignment of wrapped flex lines.
    get_align_content => align_content: AlignContent;
    /// The main-axis alignment of a flex container.
    get_justify_content => justify_content: JustifyContent;
    /// The positioning mode.
    get_position => position: Position;
    /// The paint order within the stacking context.
    get_z_index => z_index: i32;
    /// Whether the node creates a stacking context.
    get_stacking_context => stacking_context: bool;
    /// Whether drag selection is confined to the node's subtree.
    get_selection_boundary => selection_boundary: bool;
    /// Whether the subtree can be selected with the mouse.
    get_selectable => selectable: bool;
    /// The background of selected text.
    get_selection_bg => selection_bg: Color;
    /// The foreground of selected text.
    get_selection_fg => selection_fg: Color;
    /// Whether text is bold.
    get_bold => bold: bool;
    /// Whether text is italic.
    get_italic => italic: bool;
    /// Whether text is underlined.
    get_underline => underline: bool;
    /// Whether text is struck through.
    get_strikethrough => strikethrough: bool;
    /// Whether text is dim.
    get_dim => dim: bool;
    /// The input cursor shape.
    get_cursor_shape => cursor_shape: CursorShape;
    /// Whether text wraps at the node's width.
    get_text_wrap => text_wrap: TextWrap;
    /// Which box the background and half-block edges reach.
    get_background_clip => background_clip: BackgroundClip;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_property_has_a_getter_returning_it() {
        let mut style = Style::new();
        style.width(Length::Cells(3));
        style.height(Length::Cells(4));
        style.min_width(Length::Cells(1));
        style.opacity(0.5);
        style.color(Color::red());
        style.background(Color::blue());
        style.overflow_x(Overflow::Scroll);
        style.bold(true);
        style.inherit_z_index();

        let Style {
            width,
            height,
            min_width,
            min_height,
            max_width,
            max_height,
            padding,
            margin,
            border,
            border_color,
            half_block_edges,
            half_block_inner_color,
            half_block_outer_color,
            display,
            overflow_x,
            overflow_y,
            scroll_follow_end,
            scroll_anchor,
            scrollbar_show,
            scrollbar_hide_delay,
            scrollbar_fade_duration,
            scrollbar_charset,
            scrollbar_track_color,
            scrollbar_thumb_color,
            opacity,
            color,
            background,
            flex_direction,
            flex_basis,
            flex_grow,
            flex_shrink,
            flex_wrap,
            gap,
            align_self,
            align_items,
            align_content,
            justify_content,
            position,
            z_index,
            stacking_context,
            selection_boundary,
            selectable,
            selection_bg,
            selection_fg,
            bold,
            italic,
            underline,
            strikethrough,
            dim,
            cursor_shape,
            text_wrap,
            background_clip,
            color_vars: _,
        } = &style;

        assert_eq!(style.get_width(), width);
        assert_eq!(style.get_height(), height);
        assert_eq!(style.get_min_width(), min_width);
        assert_eq!(style.get_min_height(), min_height);
        assert_eq!(style.get_max_width(), max_width);
        assert_eq!(style.get_max_height(), max_height);
        assert_eq!(style.get_padding(), padding);
        assert_eq!(style.get_margin(), margin);
        assert_eq!(style.get_border(), border);
        assert_eq!(style.get_border_color(), border_color);
        assert_eq!(style.get_half_block_edges(), half_block_edges);
        assert_eq!(style.get_half_block_inner_color(), half_block_inner_color);
        assert_eq!(style.get_half_block_outer_color(), half_block_outer_color);
        assert_eq!(style.get_display(), display);
        assert_eq!(style.get_overflow_x(), overflow_x);
        assert_eq!(style.get_overflow_y(), overflow_y);
        assert_eq!(style.get_scroll_follow_end(), scroll_follow_end);
        assert_eq!(style.get_scroll_anchor(), scroll_anchor);
        assert_eq!(style.get_scrollbar_show(), scrollbar_show);
        assert_eq!(style.get_scrollbar_hide_delay(), scrollbar_hide_delay);
        assert_eq!(style.get_scrollbar_fade_duration(), scrollbar_fade_duration);
        assert_eq!(style.get_scrollbar_charset(), scrollbar_charset);
        assert_eq!(style.get_scrollbar_track_color(), scrollbar_track_color);
        assert_eq!(style.get_scrollbar_thumb_color(), scrollbar_thumb_color);
        assert_eq!(style.get_opacity(), opacity);
        assert_eq!(style.get_color(), color);
        assert_eq!(style.get_background(), background);
        assert_eq!(style.get_flex_direction(), flex_direction);
        assert_eq!(style.get_flex_basis(), flex_basis);
        assert_eq!(style.get_flex_grow(), flex_grow);
        assert_eq!(style.get_flex_shrink(), flex_shrink);
        assert_eq!(style.get_flex_wrap(), flex_wrap);
        assert_eq!(style.get_gap(), gap);
        assert_eq!(style.get_align_self(), align_self);
        assert_eq!(style.get_align_items(), align_items);
        assert_eq!(style.get_align_content(), align_content);
        assert_eq!(style.get_justify_content(), justify_content);
        assert_eq!(style.get_position(), position);
        assert_eq!(style.get_z_index(), z_index);
        assert_eq!(style.get_stacking_context(), stacking_context);
        assert_eq!(style.get_selection_boundary(), selection_boundary);
        assert_eq!(style.get_selectable(), selectable);
        assert_eq!(style.get_selection_bg(), selection_bg);
        assert_eq!(style.get_selection_fg(), selection_fg);
        assert_eq!(style.get_bold(), bold);
        assert_eq!(style.get_italic(), italic);
        assert_eq!(style.get_underline(), underline);
        assert_eq!(style.get_strikethrough(), strikethrough);
        assert_eq!(style.get_dim(), dim);
        assert_eq!(style.get_cursor_shape(), cursor_shape);
        assert_eq!(style.get_text_wrap(), text_wrap);
        assert_eq!(style.get_background_clip(), background_clip);
    }
}
