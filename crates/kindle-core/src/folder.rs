//! Navigation dans le dossier d'un média : liste triée des fichiers frères,
//! précédent/suivant (avec bouclage) et voisins à précharger.

use crate::media::{self, MediaKind};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct FolderNav {
    dir: PathBuf,
    entries: Vec<PathBuf>,
    index: usize,
}

impl FolderNav {
    /// Liste le dossier de `current` et se positionne dessus.
    ///
    /// Seuls les fichiers du même type que `current` (image ou vidéo) sont
    /// retenus, triés en ordre naturel. Si `current` n'existe pas (encore),
    /// il est quand même inséré à sa place pour rester navigable.
    pub fn open(current: &Path) -> std::io::Result<Self> {
        let kind = media::kind_of(current);
        let dir = current
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let mut entries = list_dir(&dir, kind)?;
        if !entries.iter().any(|p| p == current) {
            entries.push(current.to_path_buf());
            sort_natural(&mut entries);
        }
        let index = entries.iter().position(|p| p == current).unwrap_or(0);
        Ok(Self { dir, entries, index })
    }

    /// Construit une navigation à partir d'une liste explicite (tests, sélection multiple).
    pub fn from_entries(dir: PathBuf, mut entries: Vec<PathBuf>, current: &Path) -> Self {
        sort_natural(&mut entries);
        let index = entries.iter().position(|p| p == current).unwrap_or(0);
        Self { dir, entries, index }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn entries(&self) -> &[PathBuf] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn current(&self) -> Option<&Path> {
        self.entries.get(self.index).map(PathBuf::as_path)
    }

    /// Passe au suivant (boucle à la fin) et renvoie le nouveau chemin.
    pub fn next(&mut self) -> Option<&Path> {
        if self.entries.is_empty() {
            return None;
        }
        self.index = (self.index + 1) % self.entries.len();
        self.current()
    }

    /// Passe au précédent (boucle au début) et renvoie le nouveau chemin.
    pub fn prev(&mut self) -> Option<&Path> {
        if self.entries.is_empty() {
            return None;
        }
        self.index = (self.index + self.entries.len() - 1) % self.entries.len();
        self.current()
    }

    pub fn first(&mut self) -> Option<&Path> {
        self.index = 0;
        self.current()
    }

    pub fn last(&mut self) -> Option<&Path> {
        self.index = self.entries.len().saturating_sub(1);
        self.current()
    }

    pub fn go_to(&mut self, index: usize) -> Option<&Path> {
        if index < self.entries.len() {
            self.index = index;
        }
        self.current()
    }

    /// Chemins à précharger autour de la position courante, du plus proche
    /// au plus lointain : suivant, précédent, suivant+1, précédent-1…
    pub fn neighbors(&self, radius: usize) -> Vec<PathBuf> {
        let n = self.entries.len();
        let mut out = Vec::new();
        if n <= 1 {
            return out;
        }
        for step in 1..=radius {
            for offset in [step as isize, -(step as isize)] {
                let i = (self.index as isize + offset).rem_euclid(n as isize) as usize;
                if i != self.index && !out.contains(&self.entries[i]) {
                    out.push(self.entries[i].clone());
                }
            }
        }
        out
    }

    /// Retire un chemin (après suppression) en gardant une position cohérente :
    /// si c'était le fichier courant, on passe au suivant (au précédent en fin de liste).
    pub fn remove(&mut self, path: &Path) {
        if let Some(pos) = self.entries.iter().position(|p| p == path) {
            self.entries.remove(pos);
            if pos < self.index || self.index >= self.entries.len() {
                self.index = self.index.saturating_sub(1);
            }
        }
    }

    /// Relit le dossier (après un ajout externe) en restant sur le même fichier.
    pub fn refresh(&mut self) -> std::io::Result<()> {
        let current = self.current().map(Path::to_path_buf);
        let kind = current.as_deref().and_then(media::kind_of);
        self.entries = list_dir(&self.dir, kind)?;
        if let Some(cur) = current {
            self.index = self.entries.iter().position(|p| *p == cur).unwrap_or(0);
        }
        Ok(())
    }
}

/// Liste les médias d'un dossier (non récursif), filtrés par type si fourni.
pub fn list_dir(dir: &Path, kind: Option<MediaKind>) -> std::io::Result<Vec<PathBuf>> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.path())
        .filter(|p| match (kind, media::kind_of(p)) {
            (Some(want), Some(got)) => want == got,
            (None, Some(_)) => true,
            _ => false,
        })
        .collect();
    sort_natural(&mut entries);
    Ok(entries)
}

pub fn sort_natural(entries: &mut [PathBuf]) {
    entries.sort_by(|a, b| {
        let an = a.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let bn = b.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        crate::natural::compare(an, bn)
    });
}
