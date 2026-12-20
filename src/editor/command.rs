//! Terminal command interpreter used by `runity edit`.

use crate::math::Vec3;

use super::{Editor, EditorMode, DEFAULT_STEP};

fn fmt_vec(v: Vec3) -> String {
    format!("({:.2}, {:.2}, {:.2})", v.x, v.y, v.z)
}

fn parse_three(args: &[&str]) -> Option<Vec3> {
    if args.len() != 3 {
        return None;
    }
    let x = args[0].parse::<f32>().ok()?;
    let y = args[1].parse::<f32>().ok()?;
    let z = args[2].parse::<f32>().ok()?;
    let v = Vec3::new(x, y, z);
    if v.is_finite() {
        Some(v)
    } else {
        None
    }
}

fn clean_path(rest: &str) -> String {
    let trimmed = rest.trim();
    if trimmed.len() >= 2 {
        let bytes = trimmed.as_bytes();
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return trimmed[1..trimmed.len() - 1].trim().to_string();
        }
    }
    trimmed.to_string()
}

impl Editor {
    /// Runs one terminal editor command and returns a printable result line.
    ///
    /// Commands: `help`, `ls`/`hierarchy`, `select <id|name|none>`, `inspect`, `create <name>`,
    /// `move x y z`, `rotate x y z`, `scale x y z`, `rename <name>`, `duplicate`, `delete`,
    /// `undo`, `redo`, `play`, `pause`, `resume`, `step [dt]`, `stop`, `save <path>`,
    /// `open`/`load <path>`, `stats`, `mode`, `quit`. Errors start with `Error:`.
    pub fn run_command(&mut self, line: &str) -> String {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return "Error: empty command (type 'help' for commands)".to_string();
        }
        let (cmd_raw, rest) = match trimmed.find(char::is_whitespace) {
            Some(i) => (&trimmed[..i], trimmed[i..].trim()),
            None => (trimmed, ""),
        };
        let cmd = cmd_raw.to_ascii_lowercase();
        let args: Vec<&str> = rest.split_whitespace().collect();
        match cmd.as_str() {
            "help" | "?" => help_text().to_string(),
            "ls" | "hierarchy" | "tree" => {
                let nodes = self.hierarchy();
                if nodes.is_empty() {
                    return "(empty scene)".to_string();
                }
                let mut out = String::new();
                for node in nodes {
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    let indent = "  ".repeat(node.depth);
                    let active = if node.active { "" } else { " (inactive)" };
                    let comps = if node.components.is_empty() {
                        String::new()
                    } else {
                        format!(" [{}]", node.components.join(", "))
                    };
                    out.push_str(&format!(
                        "{indent}#{} {}{}{}",
                        node.id, node.name, comps, active
                    ));
                }
                out
            }
            "select" => {
                if args.is_empty() {
                    return "Error: usage: select <id|name|none>".to_string();
                }
                let target = if args.len() == 1 && args[0].eq_ignore_ascii_case("none") {
                    None
                } else {
                    let name = args.join(" ");
                    let id = if args.len() == 1 {
                        args[0]
                            .parse::<u64>()
                            .ok()
                            .filter(|id| self.engine.scene.contains(*id))
                    } else {
                        None
                    };
                    match id.or_else(|| self.engine.scene.find_game_object(&name)) {
                        Some(id) => Some(id),
                        None => return format!("Error: no object matches '{name}'"),
                    }
                };
                self.select(target);
                match self.selected {
                    Some(id) => {
                        let name = self
                            .engine
                            .scene
                            .get(id)
                            .map(|o| o.name.clone())
                            .unwrap_or_default();
                        format!("Selected #{id} '{name}'")
                    }
                    None => "Selection cleared".to_string(),
                }
            }
            "inspect" | "inspector" | "show" => match self.inspector() {
                None => "No selection".to_string(),
                Some(m) => {
                    let comps = if m.components.is_empty() {
                        "(none)".to_string()
                    } else {
                        m.components.join(", ")
                    };
                    let active = if m.active { "" } else { " (inactive)" };
                    format!(
                        "#{} '{}'{}\n  tag: {}  layer: {}  parent: {}\n  position: {}  rotation: {}\n  local position: {}  local rotation: {}\n  local scale: {}  world scale: {}\n  children: {}  components: {}",
                        m.id,
                        m.name,
                        active,
                        m.tag,
                        m.layer,
                        m.parent.map(|p| format!("#{p}")).unwrap_or_else(|| "-".to_string()),
                        fmt_vec(m.position),
                        fmt_vec(m.rotation),
                        fmt_vec(m.local_position),
                        fmt_vec(m.local_rotation),
                        fmt_vec(m.local_scale),
                        fmt_vec(m.scale),
                        m.child_count,
                        comps
                    )
                }
            },
            "create" | "new" => {
                if args.is_empty() {
                    return "Error: usage: create <name>".to_string();
                }
                let name = rest.to_string();
                let id = self.create_object(&name);
                format!("Created #{id} '{name}'")
            }
            "move" | "rotate" | "scale" => {
                let Some(v) = parse_three(&args) else {
                    return format!("Error: usage: {cmd} x y z (finite numbers)");
                };
                let Some(id) = self.selected else {
                    return "Error: nothing selected".to_string();
                };
                let ok = match cmd.as_str() {
                    "move" => self.move_selected(v),
                    "rotate" => self.rotate_selected(v),
                    _ => self.scale_selected(v),
                };
                if !ok {
                    return "Error: could not modify selection".to_string();
                }
                let Some(obj) = self.engine.scene.get(id) else {
                    return "Error: selection no longer exists".to_string();
                };
                match cmd.as_str() {
                    "move" => format!("Moved #{id} to {}", fmt_vec(self.engine.scene.position(id))),
                    "rotate" => format!(
                        "Rotated #{id} to {}",
                        fmt_vec(self.engine.scene.euler_angles(id))
                    ),
                    _ => format!("Scaled #{id} to {}", fmt_vec(obj.transform.local_scale)),
                }
            }
            "rename" => {
                if rest.is_empty() {
                    return "Error: usage: rename <name>".to_string();
                }
                if self.selected.is_none() {
                    return "Error: nothing selected".to_string();
                }
                let Some(id) = self.selected else {
                    return "Error: nothing selected".to_string();
                };
                if !self.rename_selected(rest) {
                    return "Error: could not rename selection".to_string();
                }
                format!("Renamed #{id} to '{}'", rest.trim())
            }
            "duplicate" | "dup" => match self.duplicate_selected() {
                Some(new_id) => format!("Duplicated as #{new_id}"),
                None => "Error: nothing selected".to_string(),
            },
            "delete" | "remove" | "rm" => {
                let Some(id) = self.selected else {
                    return "Error: nothing selected".to_string();
                };
                if self.delete_selected() {
                    format!("Deleted #{id}")
                } else {
                    "Error: could not delete selection".to_string()
                }
            }
            "undo" => match self.undo_with_label() {
                Some(label) => format!("Undid: {label}"),
                None => "Nothing to undo".to_string(),
            },
            "redo" => match self.redo_with_label() {
                Some(label) => format!("Redid: {label}"),
                None => "Nothing to redo".to_string(),
            },
            "play" => {
                if self.play() {
                    "Playing".to_string()
                } else {
                    format!("Error: cannot play in {} mode", self.mode)
                }
            }
            "pause" => {
                if self.pause() {
                    "Paused".to_string()
                } else {
                    format!("Error: not playing (mode: {})", self.mode)
                }
            }
            "resume" => {
                if self.resume() {
                    "Playing".to_string()
                } else {
                    format!("Error: not paused (mode: {})", self.mode)
                }
            }
            "step" => {
                let dt = if args.is_empty() {
                    DEFAULT_STEP
                } else if args.len() == 1 {
                    match args[0].parse::<f32>() {
                        Ok(v) if v.is_finite() && v > 0.0 => v,
                        _ => return "Error: step dt must be a positive finite number".to_string(),
                    }
                } else {
                    return "Error: usage: step [dt]".to_string();
                };
                if self.mode == EditorMode::Edit {
                    return "Error: not playing or paused".to_string();
                }
                self.step_dt(dt);
                format!("Stepped: t={:.3} mode={}", self.engine.time.time, self.mode)
            }
            "stop" => {
                if self.stop() {
                    "Stopped".to_string()
                } else {
                    "Error: not playing or paused".to_string()
                }
            }
            "save" => {
                let path = clean_path(rest);
                if path.is_empty() {
                    return "Error: usage: save <path>".to_string();
                }
                match self.save_scene(&path) {
                    Ok(()) => format!("Saved scene to '{path}'"),
                    Err(e) => format!("Error: {e}"),
                }
            }
            "open" | "load" => {
                let path = clean_path(rest);
                if path.is_empty() {
                    return "Error: usage: open <path>".to_string();
                }
                match self.open_scene(&path) {
                    Ok(()) => format!(
                        "Opened scene '{}' ({} objects)",
                        self.engine.scene.name,
                        self.engine.scene.object_count()
                    ),
                    Err(e) => format!("Error: {e}"),
                }
            }
            "stats" | "status" => {
                let components: usize = self
                    .engine
                    .scene
                    .objects
                    .values()
                    .map(|o| o.components.len())
                    .sum();
                format!(
                    "mode: {}  objects: {}  roots: {}  components: {}  selected: {}  undo: {}  redo: {}",
                    self.mode,
                    self.engine.scene.object_count(),
                    self.engine.scene.root_count(),
                    components,
                    self.selected.map(|id| format!("#{id}")).unwrap_or_else(|| "-".to_string()),
                    self.undo_stack.len(),
                    self.redo_stack.len()
                )
            }
            "mode" => self.mode.label().to_string(),
            "quit" | "exit" => "Quit".to_string(),
            _ => format!("Error: unknown command '{cmd_raw}' (type 'help' for commands)"),
        }
    }
}

fn help_text() -> &'static str {
    "Commands:\n  help                          show this help\n  ls | hierarchy                list scene objects depth-first\n  select <id|name|none>         select an object\n  inspect                       show the selected object\n  create <name>                 create and select an empty object\n  move x y z                    move selection (world delta)\n  rotate x y z                  rotate selection (Euler delta, degrees)\n  scale x y z                   add to selection's local scale\n  rename <name>                 rename selection\n  duplicate                     duplicate selection subtree\n  delete                        delete selection subtree\n  undo | redo                   undo or redo an edit-mode change\n  play | pause | resume | stop  simulation control (stop restores the scene)\n  step [dt]                     advance one frame while playing/paused\n  save <path> | open <path>     save or load a scene JSON file\n  stats | mode                  show editor status\n  quit                          leave the editor REPL"
}
