//! Drawings of other programs on a board.

use nova_core::{Bundle, BundleNames, Command, Contour, Drawing, Id, Ink, Object, Plane, Project};

use super::{BoardEditor, BoardItem, BoardTool, Step};

impl BoardEditor {
    /// Puts a drawing on the board, such as a logo, and selects it. If it is
    /// of several pieces, they are a group that is called `name`.
    ///
    /// Returns nothing if there is nothing to draw.
    pub fn place_artwork(
        &mut self,
        project: &Project,
        inks: Vec<Ink>,
        plane: Plane,
        name: &str,
    ) -> Option<Step> {
        let drawings = inks.into_iter().map(|ink| {
            let net = None;
            (Id::new_v4(), Object::Drawing(Drawing { plane, net, ink }))
        });
        let drawings: Vec<(Id, Object)> = drawings.collect();
        let ids: Vec<Id> = drawings.iter().map(|(id, _)| *id).collect();
        if ids.is_empty() {
            return None;
        }
        let commands = drawings.into_iter();
        let mut commands: Vec<Command> = commands
            .map(|(id, object)| Command::Add(id, object))
            .collect();
        if ids.len() > 1 {
            let group = Bundle {
                name: BundleNames::new(&project.board.groups).take(name),
                members: ids.iter().copied().collect(),
                ..Bundle::default()
            };
            commands.push(Command::Add(Id::new_v4(), Object::BoardGroup(group)));
        }
        // It is likely to be moved next.
        self.tool = BoardTool::Select;
        self.fresh = ids.into_iter().map(BoardItem::Object).collect();
        Some(Step {
            name: format!("Place {name}"),
            commands,
        })
    }

    /// Cuts the board along other lines than before, of which the first one is
    /// its outline, and selects them.
    ///
    /// Returns nothing if there are none.
    pub fn take_edges(&mut self, project: &Project, contours: Vec<Contour>) -> Option<Step> {
        let mut contours = contours.into_iter();
        let outline = contours.next()?;
        let before = project.board.cuts.keys().copied();
        let mut commands = self.leaving(project, &before.clone().collect());
        commands.extend(before.map(Command::Remove));
        commands.push(Command::SetOutline(Some(outline)));
        self.tool = BoardTool::Select;
        self.fresh = vec![BoardItem::Outline];
        for contour in contours {
            let id = Id::new_v4();
            commands.push(Command::Add(id, Object::Cut(contour)));
            self.fresh.push(BoardItem::Object(id));
        }
        Some(Step {
            name: "Take over the outline".to_string(),
            commands,
        })
    }
}
