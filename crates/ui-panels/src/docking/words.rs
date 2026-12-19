//! Built-in words of the docking family.

craft_ui::words! {
    /// The words of the dock's handles and chrome.
    pub struct DockWords {
        resize: "splitter.resize" = "Resize panels";
        /// The name of a pair's fold button while its second pane is folded. `{pane}` stands for the pane's name.
        show_pane: template "splitter.show" = "Show {pane}";
        /// The name of a pair's fold button while its second pane shows. `{pane}` stands for the pane's name.
        hide_pane: template "splitter.hide" = "Hide {pane}";
        /// The name of the dock area for assistive technology.
        panels: "dockRoot.panels" = "Panels";
        resize_window: "floatingGroup.resize" = "Resize panel window";
        /// The name of a group's drag bar and top border. `{name}` stands for the label of the panel the group shows.
        move_group: template "dockGroup.move" = "Move tab group";
        /// The name of a column bar. `{name}` stands for the labels of the panels the column's groups show, joined
        /// by ", ".
        move_column: template "dockColumn.move" = "Move panel column";
        collapse_column: "dockColumn.collapse" = "Collapse column to icons";
        expand_column: "dockColumn.expand" = "Expand column";
        /// The double arrow of a stepped column at one step, which widens it to two.
        two_steps: "dockColumn.twoSteps" = "Show in two columns";
        /// The double arrow of a stepped column at more than one step, which narrows it to one.
        one_step: "dockColumn.oneStep" = "Show in one column";
        move_window: "floatingGroup.move" = "Move panel window";
        close_window: "floatingGroup.close" = "Close panel window";
        /// The tooltip and accessible name of the panel-menu button.
        panel_menu: "dockGroup.panelMenu" = "Panel Menu";
        /// The tooltip and accessible name of the Float button in a flyout's header.
        float_panel: "dockGroup.float" = "Float";
        /// The name of the close button in a titled group's header.
        close_panel: template "dockGroup.closePanel" = "Close {name}";

        /// The name of the workspace switcher's select.
        choose_workspace: "workspaceSwitcher.choose" = "Choose a workspace";
        /// The name of the switcher's command menu.
        workspace_menu: "workspaceSwitcher.menu" = "Workspace";

        /// Said while a panel is dragged live, when a release would add it to a group's tabs. `{name}` stands for the
        /// dragged panel's label, `{target}` for the label of the panel the group shows.
        drag_to_tabs: template "dockDrag.tabs" = "Release to add {name} to the tabs of {target}";
        /// Said while a panel is dragged live, when a release would dock it beside a group. `{name}` stands for the
        /// dragged panel's label, `{target}` for the label of the panel the group shows.
        drag_beside: template "dockDrag.beside" = "Release to dock {name} beside {target}";
        /// Said while a panel is dragged live, when a release would dock it as a new column of a dock. `{name}` stands
        /// for the dragged panel's label.
        drag_to_column: template "dockDrag.column" = "Release to dock {name} in a new column";
        /// Said while a panel is dragged live, when a release would dock it along an edge of the layout. `{name}` stands
        /// for the dragged panel's label.
        drag_to_edge: template "dockDrag.edge" = "Release to dock {name} along the edge";
        /// Said while a panel is dragged live, when a release would open a new dock with it. `{name}` stands for the
        /// dragged panel's label.
        drag_to_new_dock: template "dockDrag.newDock" = "Release to open a new dock with {name}";
        /// Said while a panel is dragged live, when a release would float it where it shows. `{name}` stands for the
        /// dragged panel's label.
        drag_to_float: template "dockDrag.float" = "Release to float {name} here";
        /// Said while a panel is dragged live, when a release would leave it where it was. `{name}` stands for the
        /// dragged panel's label.
        drag_home: template "dockDrag.home" = "Release to leave {name} where it was";

        // PaneArea
        /// The name of a pane's menu.
        pane_menu: "paneArea.menu" = "Pane options";
    }
}
