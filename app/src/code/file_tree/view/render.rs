use warpui::elements::{
    Container, DraggableState, Element, Flex, MainAxisSize, MouseStateHandle, ParentElement,
};
use warpui::fonts::{Properties, Weight};

use super::{FileTreeItem, ITEM_FONT_SIZE, ITEM_PADDING};
use crate::code::icon_from_file_path;
use crate::ui_components::item_highlight::ImageOrIcon;
use crate::{appearance::Appearance, ui_components::icons::Icon};
use warp_core::ui::theme::color::internal_colors;

impl FileTreeItem {
    pub(super) fn to_render_state(
        &self,
        is_expanded: Option<bool>,
        appearance: &Appearance,
    ) -> RenderState {
        match self {
            FileTreeItem::File {
                metadata,
                mouse_state_handle,
                depth,
                draggable_state,
            } => {
                let display_name = metadata
                    .path
                    .file_name()
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| String::from("File"));

                let icon_from_file_path =
                    icon_from_file_path(metadata.path.as_str(), appearance).map(ImageOrIcon::Image);

                RenderState {
                    display_name,
                    icon: icon_from_file_path.unwrap_or(ImageOrIcon::Icon(Icon::File)),
                    is_expanded,
                    depth: *depth,
                    mouse_state: mouse_state_handle.clone(),
                    draggable_state: draggable_state.clone(),
                    is_ignored: metadata.ignored,
                }
            }
            FileTreeItem::DirectoryHeader {
                directory,
                mouse_state_handle,
                depth,
                draggable_state,
            } => {
                let display_name = directory
                    .path
                    .file_name()
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| String::from("Folder"));
                RenderState {
                    display_name,
                    icon: ImageOrIcon::Icon(Icon::Folder),
                    is_expanded,
                    depth: *depth,
                    mouse_state: mouse_state_handle.clone(),
                    draggable_state: draggable_state.clone(),
                    is_ignored: directory.ignored,
                }
            }
            FileTreeItem::SectionLabel { .. } => {
                unreachable!(
                    "to_render_state called on SectionLabel — use render_section_label instead"
                )
            }
        }
    }
}

/// Renders a non-interactive all-caps section heading row.
/// Used for dot-directory roots and the RECENT header in OnlyMarkdown mode.
pub(super) fn render_section_label(label: &str, appearance: &Appearance) -> Box<dyn Element> {
    let theme = appearance.theme();
    let text_color = internal_colors::neutral_5(theme);

    let text = warpui::elements::Text::new_inline(
        label.to_ascii_uppercase(),
        appearance.ui_font_family(),
        ITEM_FONT_SIZE,
    )
    .with_color(text_color)
    .with_style(Properties::default().weight(Weight::Semibold))
    .finish();

    let mut row = Flex::row();
    row.add_child(Container::new(text).with_padding_left(8.).finish());

    Container::new(row.with_main_axis_size(MainAxisSize::Max).finish())
        .with_padding_top(ITEM_PADDING)
        .with_padding_bottom(ITEM_PADDING)
        .finish()
}

pub(super) struct RenderState {
    pub display_name: String,
    pub icon: ImageOrIcon,
    pub is_expanded: Option<bool>,
    pub depth: usize,
    pub mouse_state: MouseStateHandle,
    pub draggable_state: DraggableState,
    pub is_ignored: bool,
}
