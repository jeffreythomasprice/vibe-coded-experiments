//! The poses a character is drawn in, and the names of their sprites. The sprite tool
//! writes them and the game reads them.

/// Which way a character looks on the screen. `Down` is toward the viewer.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Facing {
    #[default]
    Down,
    Up,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Idle,
    Walk,
}

/// Every action has two frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    A,
    B,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pose {
    pub facing: Facing,
    pub action: Action,
    pub frame: Frame,
}

impl Facing {
    pub const ALL: [Self; 4] = [Self::Down, Self::Up, Self::Left, Self::Right];

    fn name(self) -> &'static str {
        match self {
            Self::Down => "down",
            Self::Up => "up",
            Self::Left => "left",
            Self::Right => "right",
        }
    }
}

impl Pose {
    /// Every pose facing one way.
    pub fn facing(facing: Facing) -> [Self; 4] {
        [
            (Action::Idle, Frame::A),
            (Action::Idle, Frame::B),
            (Action::Walk, Frame::A),
            (Action::Walk, Frame::B),
        ]
        .map(|(action, frame)| Self {
            facing,
            action,
            frame,
        })
    }

    /// The file stem of the sprite of `character` in this pose.
    pub fn sprite_name(self, character: &str) -> String {
        let action = match self.action {
            Action::Idle => "idle",
            Action::Walk => "walk",
        };
        let frame = match self.frame {
            Frame::A => "a",
            Frame::B => "b",
        };
        format!("{character}_{}_{action}_{frame}", self.facing.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprite_names_are_distinct() {
        let mut names: Vec<_> = Facing::ALL
            .into_iter()
            .flat_map(Pose::facing)
            .map(|pose| pose.sprite_name("x"))
            .collect();
        assert_eq!(names.first().map(String::as_str), Some("x_down_idle_a"));
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 16);
    }
}
