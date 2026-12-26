//! Copies of the painting between events. After a change to an earlier stroke, only the events
//! after the last copy before it are painted again.

use super::{gpu, Command, ServeSession};
use crate::project;
use std::{collections::HashSet, sync::Arc};

pub(super) const STRIDE: usize = 64;
const MOST: usize = 8;
/// The most memory for the checkpoints of a session, with those of the drawings that are set
/// aside. A new one can take as much again until the older ones have made room.
pub(super) const MOST_BYTES: usize = 1 << 30;
/// Checkpoints share each piece of this size that is the same in the one before.
const PIECE: usize = 4 << 20;

pub(super) struct Checkpoint {
    pub event_index: usize,
    tile_state: bool,
    /// The project, compressed piece by piece.
    pieces: Vec<Arc<[u8]>>,
    coats: Option<gpu::Coats>,
}

/// Counts pieces that several checkpoints share once.
fn bytes<'a>(checkpoints: impl Iterator<Item = &'a Checkpoint>) -> usize {
    let mut seen = HashSet::new();
    checkpoints
        .flat_map(|checkpoint| &checkpoint.pieces)
        .filter(|piece| seen.insert(Arc::as_ptr(piece).cast::<u8>()))
        .map(|piece| piece.len())
        .sum()
}

/// Whether a checkpoint `end` events into a recording is still there when all `total` events
/// are painted. Later ones replace the others.
fn stays(end: usize, total: usize) -> bool {
    end < total && (total - end - 1) / STRIDE < MOST - 1
}

impl ServeSession {
    #[cfg(test)]
    pub fn checkpoint_events(&self) -> Vec<usize> {
        self.checkpoints.iter().map(|c| c.event_index).collect()
    }

    /// Everything on the easel, for comparing two ways to paint it.
    #[cfg(test)]
    pub fn painting(&self) -> Vec<u8> {
        self.paint
            .readback_project_bytes(&self.device, &self.queue)
            .unwrap()
    }

    pub fn checkpoint_bytes(&self) -> usize {
        let parked = self.plates.extras();
        let parked = parked.flat_map(|progress| &progress.checkpoints);
        bytes(self.checkpoints.iter().chain(parked))
    }

    /// Keeps a checkpoint after the events painted so far, if one is worth it here.
    pub(super) fn pass_checkpoint(&mut self) {
        let total = self.recording.events.len();
        let first = self.checkpoints.is_empty() && self.applied_len < total;
        if first || stays(self.applied_len, total) {
            self.save_checkpoint();
        }
    }

    /// A checkpoint only saves time later, so one that doesn't fit in memory is left out.
    pub(super) fn save_checkpoint(&mut self) {
        let Ok(pieces) = self.compress_painting() else {
            return;
        };
        if self.checkpoints.len() >= MOST {
            // The first one is the blank canvas, and the oldest of the others goes.
            self.checkpoints.remove(1);
        }
        self.checkpoints.push(Checkpoint {
            event_index: self.applied_len,
            tile_state: self.tile_state,
            pieces,
            coats: self.paint.coats().cloned(),
        });
        self.make_room();
    }

    fn compress_painting(&self) -> Result<Vec<Arc<[u8]>>, String> {
        let before = self.checkpoints.last().map_or(&[][..], |last| &last.pieces);
        let mut pieces: Vec<Arc<[u8]>> = Vec::new();
        let mut new = 0;
        self.paint
            .read_project_in_pieces(&self.device, &self.queue, |passage| {
                let start = pieces.len();
                std::thread::scope(|scope| {
                    let workers: Vec<_> = (start..)
                        .zip(passage.chunks(PIECE))
                        .map(|(index, piece)| {
                            scope.spawn(move || {
                                let piece = project::rle_encode_u32(piece);
                                let same = before.get(index).filter(|before| before[..] == piece);
                                same.cloned().unwrap_or_else(|| piece.into())
                            })
                        })
                        .collect();
                    let workers = workers.into_iter();
                    pieces.extend(workers.map(|worker| worker.join().unwrap()));
                });
                for (index, piece) in pieces.iter().enumerate().skip(start) {
                    let shared = before.get(index).is_some_and(|b| Arc::ptr_eq(b, piece));
                    new += if shared { 0 } else { piece.len() };
                }
                if new > MOST_BYTES {
                    return Err("This painting is too large for a checkpoint.".into());
                }
                Ok(())
            })?;
        Ok(pieces)
    }

    /// Drops checkpoints of the drawings that were set aside first, then the oldest here.
    fn make_room(&mut self) {
        while self.checkpoint_bytes() > MOST_BYTES {
            let mut parked = self.plates.extras_mut();
            if let Some(oldest) = parked.find(|progress| !progress.checkpoints.is_empty()) {
                oldest.checkpoints.clear();
                continue;
            }
            drop(parked);
            // What starts a recording is small, unless a picture lies under the paint.
            let oldest = usize::from(self.checkpoints.len() > 1);
            self.checkpoints.remove(oldest);
        }
    }

    /// Returns to the last checkpoint before `dirty_from`. False if there is none.
    pub(super) fn return_to_checkpoint(&mut self, dirty_from: usize) -> Result<bool, String> {
        let before = |checkpoint: &Checkpoint| checkpoint.event_index <= dirty_from;
        let Some(position) = self.checkpoints.iter().rposition(before) else {
            // Glass can start at its original desk without a checkpoint at zero.
            // No saved prefix survives a change before the first checkpoint.
            self.checkpoints.clear();
            return Ok(false);
        };
        self.checkpoints.truncate(position + 1);
        let checkpoint = &self.checkpoints[position];
        let size = self.paint.dims.project_bytes() as usize;
        let mut painting = Vec::with_capacity(size);
        for piece in &checkpoint.pieces {
            project::rle_decode_onto(piece, &mut painting, size)?;
        }
        if painting.len() != size {
            return Err("A checkpoint has another size than the canvas.".into());
        }
        self.tile_state = checkpoint.tile_state;
        self.paint.tile = checkpoint.tile_state;
        self.applied_len = checkpoint.event_index;
        let coats = checkpoint.coats.clone();
        self.submit_commands(&[
            Command::LoadProject(Arc::new(painting)),
            Command::SetCoats(coats),
        ]);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_checkpoints_that_stay_are_made() {
        for total in [0, 1, 64, 65, 448, 449, 512, 513, 1959, 2048] {
            let ends = || (1..).map(|n| n * STRIDE).take_while(|end| *end < total);
            // What is left when every one is made and later ones replace the oldest.
            let mut left = vec![0];
            for end in ends() {
                if left.len() == MOST {
                    left.remove(1);
                }
                left.push(end);
            }
            let made: Vec<_> = ends().filter(|end| stays(*end, total)).collect();
            assert_eq!(made, left[1..], "{total} events");
        }
    }

    #[test]
    fn shared_pieces_count_once() {
        let checkpoint = |pieces: &[&Arc<[u8]>]| Checkpoint {
            event_index: 0,
            tile_state: false,
            pieces: pieces.iter().map(|piece| Arc::clone(piece)).collect(),
            coats: None,
        };
        let [a, b, c] = [3, 5, 7].map(|size| Arc::from(vec![1u8; size]));
        let checkpoints = [checkpoint(&[&a, &b]), checkpoint(&[&a, &c])];
        assert_eq!(bytes(checkpoints.iter()), 15);
    }

    #[test]
    fn compressed_pieces_open_again() {
        let words: Vec<u32> = (0..5000)
            .map(|n| if n % 900 < 600 { 7 } else { n })
            .collect();
        let bytes: &[u8] = bytemuck::cast_slice(&words);
        let mut opened = Vec::new();
        for piece in bytes.chunks(1024) {
            let piece = project::rle_encode_u32(piece);
            project::rle_decode_onto(&piece, &mut opened, bytes.len()).unwrap();
        }
        assert!(opened == bytes);
        let piece = project::rle_encode_u32(bytes);
        assert!(project::rle_decode_onto(&piece, &mut Vec::new(), bytes.len() - 4).is_err());
        let cut = &piece[..piece.len() - 2];
        assert!(project::rle_decode_onto(cut, &mut Vec::new(), bytes.len()).is_err());
    }
}
