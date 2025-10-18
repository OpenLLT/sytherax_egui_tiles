#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // hide console window on Windows in release

struct Pane {
    nr: usize,
}

#[derive(Clone)]
struct TreeBehavior {
    selected_pane: Option<usize>,
}

impl egui_tiles::Behavior<Pane> for TreeBehavior {
    fn tab_title_for_pane(&mut self, pane: &Pane) -> egui::WidgetText {
        format!("Pane {}", pane.nr).into()
    }

    fn allow_creating_tabs_on_drop(&self) -> bool {
        false
    }

    fn pane_ui(
        &mut self,
        ui: &mut egui::Ui,
        _tile_id: egui_tiles::TileId,
        pane: &mut Pane,
    ) -> egui_tiles::UiResponse {
        // Give each pane a unique color:
        let mut color = egui::epaint::Hsva::new(0.103 * pane.nr as f32, 0.5, 0.5, 1.0);
        if self.selected_pane == Some(pane.nr) {
            color = egui::epaint::Hsva::new(0.103 * pane.nr as f32, 0.8, 0.8, 1.0); // brighter if selected
        }
        ui.painter().rect_filled(ui.max_rect(), 0.0, color);

        ui.label(format!("The contents of pane {}.", pane.nr));
        ui.label(format!("Size: {:?}", ui.max_rect().size()));

        if ui.button("Select").clicked() {
            self.selected_pane = Some(pane.nr);
        }

        // You can make your pane draggable like so:
        if ui
            .add(egui::Button::new("Drag me!").sense(egui::Sense::drag()))
            .drag_started()
        {
            return egui_tiles::UiResponse::DragStarted;
        }

        egui_tiles::UiResponse::None
    }
}

struct SimpleApp {
    tree: egui_tiles::Tree<Pane>,
    selected_pane: Option<usize>,
    maximized: bool,
    maximized_parent: Option<egui_tiles::TileId>,
    previous_shares: ahash::HashMap<egui_tiles::TileId, f32>,
    previous_col_shares: Vec<f32>,
    previous_row_shares: Vec<f32>,
}

impl SimpleApp {
    fn new() -> Self {
        Self {
            tree: create_tree(),
            selected_pane: None,
            maximized: false,
            maximized_parent: None,
            previous_shares: Default::default(),
            previous_col_shares: Vec::new(),
            previous_row_shares: Vec::new(),
        }
    }
}

impl eframe::App for SimpleApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Toggle Floating").clicked() {
                    self.tree.set_floating(!self.tree.floating);
                }
                ui.label(if self.tree.floating {
                    "Floating Mode"
                } else {
                    "Tiled Mode"
                });

                let button_text = if self.maximized {
                    "Restore Layout"
                } else {
                    "Maximize Selected"
                };
                if ui.button(button_text).clicked() {
                    self.toggle_maximize();
                }
            });

            // Handle keyboard resize for selected pane
            self.handle_resize_keys(ui);

            let mut behavior = TreeBehavior {
                selected_pane: self.selected_pane,
            };
            self.tree.ui(&mut behavior, ui);
            self.selected_pane = behavior.selected_pane;
        });
    }
}

impl SimpleApp {
    fn handle_resize_keys(&mut self, ui: &mut egui::Ui) {
        if let Some(selected_nr) = self.selected_pane {
            // Find the tile_id for the selected pane
            let tile_id = self.tree.tiles.tile_ids().find(|&id| {
                matches!(self.tree.tiles.get(id), Some(egui_tiles::Tile::Pane(p)) if p.nr == selected_nr)
            });
            if let Some(tile_id) = tile_id {
                let parent_id = self.tree.tiles.parent_of(tile_id);
                if let Some(parent_id) = parent_id {
                    if let Some(tile) = self.tree.tiles.get_mut(parent_id) {
                        if let egui_tiles::Tile::Container(container) = tile {
                            match container {
                                egui_tiles::Container::Linear(linear) => {
                                    if let Some(index) =
                                        linear.children.iter().position(|&c| c == tile_id)
                                    {
                                        let dir = linear.dir;
                                        let input = ui.input(|i| i.clone());
                                        let delta = if input.key_down(egui::Key::ArrowRight) {
                                            1.0
                                        } else if input.key_down(egui::Key::ArrowLeft) {
                                            -1.0
                                        } else if input.key_down(egui::Key::ArrowUp) {
                                            if matches!(dir, egui_tiles::LinearDir::Vertical) {
                                                -1.0
                                            } else {
                                                0.0
                                            }
                                        } else if input.key_down(egui::Key::ArrowDown) {
                                            if matches!(dir, egui_tiles::LinearDir::Vertical) {
                                                1.0
                                            } else {
                                                0.0
                                            }
                                        } else {
                                            0.0
                                        };
                                        if delta != 0.0 {
                                            linear.adjust_share(linear.children[index], delta);
                                        }
                                        // Handle moving with hjkl
                                        let neighbor_index = if input.key_pressed(egui::Key::H)
                                            || input.key_pressed(egui::Key::K)
                                        {
                                            // left or up -> previous
                                            Some(index.saturating_sub(1))
                                        } else if input.key_pressed(egui::Key::L)
                                            || input.key_pressed(egui::Key::J)
                                        {
                                            // right or down -> next
                                            Some((index + 1).min(linear.children.len() - 1))
                                        } else {
                                            None
                                        };
                                        if let Some(neigh) = neighbor_index {
                                            if neigh != index {
                                                linear.swap_children(index, neigh);
                                            }
                                        }
                                    }
                                }
                                egui_tiles::Container::Grid(grid) => {
                                    // For grid, directional resize: adjust row or column share based on key
                                    let index_opt = grid.children().position(|&c| c == tile_id);
                                    if let Some(index) = index_opt {
                                        let num_cols = grid.num_cols();
                                        let row = index / num_cols;
                                        let col = index % num_cols;
                                        let input = ui.input(|i| i.clone());
                                        let (delta_row, delta_col) =
                                            if input.key_down(egui::Key::ArrowRight) {
                                                (0.0, 0.1)
                                            } else if input.key_down(egui::Key::ArrowLeft) {
                                                (0.0, -0.1)
                                            } else if input.key_down(egui::Key::ArrowDown) {
                                                (0.1, 0.0)
                                            } else if input.key_down(egui::Key::ArrowUp) {
                                                (-0.1, 0.0)
                                            } else {
                                                (0.0, 0.0)
                                            };
                                        if delta_row != 0.0 {
                                            grid.adjust_row_share(row, delta_row);
                                        }
                                        if delta_col != 0.0 {
                                            grid.adjust_col_share(col, delta_col);
                                        }
                                        // Handle moving with hjkl
                                        let neighbor_index = if input.key_pressed(egui::Key::H) {
                                            // left
                                            if col > 0 { Some(index - 1) } else { None }
                                        } else if input.key_pressed(egui::Key::L) {
                                            // right
                                            if col < num_cols - 1 {
                                                Some(index + 1)
                                            } else {
                                                None
                                            }
                                        } else if input.key_pressed(egui::Key::K) {
                                            // up
                                            if row > 0 {
                                                Some(index - num_cols)
                                            } else {
                                                None
                                            }
                                        } else if input.key_pressed(egui::Key::J) {
                                            // down
                                            let num_rows =
                                                (grid.children().count() + num_cols - 1) / num_cols;
                                            if row < num_rows - 1 {
                                                Some(index + num_cols)
                                            } else {
                                                None
                                            }
                                        } else {
                                            None
                                        };
                                        if let Some(neigh) = neighbor_index {
                                            grid.swap_children(index, neigh);
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }

    fn toggle_maximize(&mut self) {
        if self.maximized {
            // Restore
            if let Some(parent_id) = self.maximized_parent.take() {
                if let Some(tile) = self.tree.tiles.get_mut(parent_id) {
                    if let egui_tiles::Tile::Container(container) = tile {
                        match container {
                            egui_tiles::Container::Linear(linear) => {
                                linear.set_shares(self.previous_shares.clone());
                            }
                            egui_tiles::Container::Grid(grid) => {
                                grid.set_col_shares(self.previous_col_shares.clone());
                                grid.set_row_shares(self.previous_row_shares.clone());
                            }
                            _ => {}
                        }
                    }
                }
            }
            self.maximized = false;
        } else {
            // Maximize
            if let Some(selected_nr) = self.selected_pane {
                let tile_id = self.tree.tiles.tile_ids().find(|&id| {
                    matches!(self.tree.tiles.get(id), Some(egui_tiles::Tile::Pane(p)) if p.nr == selected_nr)
                });
                if let Some(tile_id) = tile_id {
                    let parent_id = self.tree.tiles.parent_of(tile_id);
                    if let Some(parent_id) = parent_id {
                        if let Some(tile) = self.tree.tiles.get_mut(parent_id) {
                            if let egui_tiles::Tile::Container(container) = tile {
                                match container {
                                    egui_tiles::Container::Linear(linear) => {
                                        let children: Vec<_> =
                                            linear.children.iter().copied().collect();
                                        if children.contains(&tile_id) {
                                            self.previous_shares = linear.clone_shares();
                                            for &child in &children {
                                                let share =
                                                    if child == tile_id { 10.0 } else { 0.1 };
                                                linear.set_share(child, share);
                                            }
                                            self.maximized_parent = Some(parent_id);
                                            self.maximized = true;
                                        }
                                    }
                                    egui_tiles::Container::Grid(grid) => {
                                        let children: Vec<_> = grid.children().collect();
                                        if children.contains(&&tile_id) {
                                            let num_cols = grid.num_cols();
                                            let index = children
                                                .iter()
                                                .position(|&&c| c == tile_id)
                                                .unwrap();
                                            let row = index / num_cols;
                                            let col = index % num_cols;
                                            self.previous_col_shares = grid.clone_col_shares();
                                            self.previous_row_shares = grid.clone_row_shares();
                                            for i in 0..grid.col_shares.len() {
                                                grid.set_col_share(
                                                    i,
                                                    if i == col { 10.0 } else { 0.1 },
                                                );
                                            }
                                            for i in 0..grid.row_shares.len() {
                                                grid.set_row_share(
                                                    i,
                                                    if i == row { 10.0 } else { 0.1 },
                                                );
                                            }
                                            self.maximized_parent = Some(parent_id);
                                            self.maximized = true;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn main() -> Result<(), eframe::Error> {
    env_logger::init(); // Log to stderr (if you run with `RUST_LOG=debug`).

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([320.0, 240.0]),
        ..Default::default()
    };

    eframe::run_native(
        "My egui App",
        options,
        Box::new(|_cc| Ok(Box::new(SimpleApp::new()))),
    )
}

fn create_tree() -> egui_tiles::Tree<Pane> {
    let mut next_view_nr = 0;
    let mut gen_pane = || {
        let pane = Pane { nr: next_view_nr };
        next_view_nr += 1;
        pane
    };

    let mut tiles = egui_tiles::Tiles::default();

    let mut tabs = vec![];
    tabs.push({
        let children = (0..7).map(|_| tiles.insert_pane(gen_pane())).collect();
        tiles.insert_horizontal_tile(children)
    });
    tabs.push({
        let cells = (0..11).map(|_| tiles.insert_pane(gen_pane())).collect();
        tiles.insert_grid_tile(cells)
    });
    tabs.push(tiles.insert_pane(gen_pane()));

    let root = tiles.insert_tab_tile(tabs);

    egui_tiles::Tree::new("my_tree", root, tiles)
}
