//! Onglets de la barre de titre.
//!
//! Un onglet affiche soit une page de navigation (Accueil, Bibliothèque…),
//! soit un document : une visionneuse photo (plusieurs possibles) ou le
//! lecteur vidéo (unique : une seule instance mpv).
//!
//! Comme dans un navigateur, cliquer dans la barre latérale remplace la page
//! de l'onglet courant ; un document ouvert n'est jamais remplacé, on bascule
//! alors sur l'onglet existant ou on en ouvre un nouveau.

use crate::screens::photo::PhotoViewer;

/// Pages de navigation (barre latérale).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Nav {
    Home,
    Photos,
    Videos,
    Library,
    Folders,
    Recents,
    Favorites,
    Settings,
}

impl Nav {
    pub fn title(self) -> &'static str {
        match self {
            Nav::Home => "Accueil",
            Nav::Photos => "Photos",
            Nav::Videos => "Vidéos",
            Nav::Library => "Bibliothèque",
            Nav::Folders => "Dossiers locaux",
            Nav::Recents => "Récents",
            Nav::Favorites => "Favoris",
            Nav::Settings => "Paramètres",
        }
    }
}

pub enum Page {
    Nav(Nav),
    Viewer(Box<PhotoViewer>),
    Player,
}

pub struct Tab {
    pub id: u64,
    pub page: Page,
}

impl Tab {
    /// Entrée de la barre latérale mise en évidence pour cet onglet.
    pub fn highlighted(&self) -> Nav {
        match &self.page {
            Page::Nav(n) => *n,
            Page::Viewer(_) => Nav::Photos,
            Page::Player => Nav::Videos,
        }
    }
}

pub struct Tabs {
    pub list: Vec<Tab>,
    pub active: usize,
    next_id: u64,
}

impl Tabs {
    pub fn new(start: Nav) -> Self {
        Self { list: vec![Tab { id: 1, page: Page::Nav(start) }], active: 0, next_id: 2 }
    }

    fn alloc(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn active(&self) -> &Tab {
        &self.list[self.active]
    }

    pub fn active_mut(&mut self) -> &mut Tab {
        &mut self.list[self.active]
    }

    pub fn active_nav(&self) -> Option<Nav> {
        match self.active().page {
            Page::Nav(n) => Some(n),
            _ => None,
        }
    }

    /// Va à une page de navigation (voir la doc du module).
    pub fn navigate(&mut self, nav: Nav) {
        if let Page::Nav(current) = &mut self.active_mut().page {
            *current = nav;
            return;
        }
        if let Some(i) = self.list.iter().position(|t| matches!(t.page, Page::Nav(n) if n == nav)) {
            self.active = i;
            return;
        }
        let id = self.alloc();
        self.list.push(Tab { id, page: Page::Nav(nav) });
        self.active = self.list.len() - 1;
    }

    /// Ouvre une visionneuse dans un nouvel onglet (ou à la place d'une page
    /// de navigation courante, pour ne pas multiplier les onglets).
    pub fn open_viewer(&mut self, mut make: impl FnMut(u64) -> PhotoViewer) -> u64 {
        if let Page::Nav(_) = self.active().page {
            let id = self.active().id;
            self.active_mut().page = Page::Viewer(Box::new(make(id)));
            return id;
        }
        let id = self.alloc();
        self.list.push(Tab { id, page: Page::Viewer(Box::new(make(id))) });
        self.active = self.list.len() - 1;
        id
    }

    pub fn focus_player(&mut self) {
        if let Some(i) = self.list.iter().position(|t| matches!(t.page, Page::Player)) {
            self.active = i;
            return;
        }
        if let Page::Nav(_) = self.active().page {
            self.active_mut().page = Page::Player;
            return;
        }
        let id = self.alloc();
        self.list.push(Tab { id, page: Page::Player });
        self.active = self.list.len() - 1;
    }

    pub fn player_active(&self) -> bool {
        matches!(self.active().page, Page::Player)
    }

    pub fn select(&mut self, index: usize) {
        if index < self.list.len() {
            self.active = index;
        }
    }

    /// Ferme un onglet ; renvoie la page fermée. Il reste toujours au moins
    /// un onglet (l'Accueil).
    pub fn close(&mut self, index: usize) -> Option<Page> {
        if index >= self.list.len() {
            return None;
        }
        let tab = self.list.remove(index);
        if self.list.is_empty() {
            let id = self.alloc();
            self.list.push(Tab { id, page: Page::Nav(Nav::Home) });
            self.active = 0;
        } else if self.active > index || self.active >= self.list.len() {
            self.active = self.active.saturating_sub(1);
        }
        Some(tab.page)
    }

    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.list.iter().position(|t| t.id == id)
    }

    pub fn viewer_mut(&mut self, id: u64) -> Option<&mut PhotoViewer> {
        self.list.iter_mut().find(|t| t.id == id).and_then(|t| match &mut t.page {
            Page::Viewer(v) => Some(v.as_mut()),
            _ => None,
        })
    }

    pub fn viewers_mut(&mut self) -> impl Iterator<Item = &mut PhotoViewer> {
        self.list.iter_mut().filter_map(|t| match &mut t.page {
            Page::Viewer(v) => Some(v.as_mut()),
            _ => None,
        })
    }

    pub fn active_viewer(&self) -> Option<&PhotoViewer> {
        match &self.active().page {
            Page::Viewer(v) => Some(v),
            _ => None,
        }
    }

}
