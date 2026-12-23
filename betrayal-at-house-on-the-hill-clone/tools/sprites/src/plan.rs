//! Deciding what goes on which sheet.

use std::collections::BTreeSet;

use data::Thing;

use crate::SpriteError;

/// `(cols, rows)` grids for each sprite size, largest first. Every cell gets an item.
fn grids(size: [u32; 2]) -> Result<&'static [(usize, usize)], SpriteError> {
    Ok(match size {
        [1, 1] => &[(3, 3), (3, 2), (2, 2), (2, 1), (1, 1)],
        [1, 2] => &[(3, 1), (2, 1), (1, 1)],
        [2, 1] => &[(2, 3), (2, 2), (1, 2), (1, 1)],
        [2, 2] => &[(2, 2), (2, 1), (1, 1)],
        [3, 1] | [3, 2] => &[(1, 1)],
        [w, h] => return Err(SpriteError::UnsupportedSize(w, h)),
    })
}

/// The fewest sheets that hold exactly `count` items, avoiding lone items on ties.
/// `grids` must include `(1, 1)`.
fn split(count: usize, grids: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut best: Vec<Vec<(usize, usize)>> = vec![Vec::new()];
    for n in 1..=count {
        let option = grids
            .iter()
            .filter(|(c, r)| c * r <= n)
            .map(|&(c, r)| {
                let mut sheets = best[n - c * r].clone();
                sheets.push((c, r));
                sheets
            })
            .min_by_key(|o| (o.len(), o.iter().filter(|(c, r)| c * r == 1).count()))
            .unwrap_or_default();
        best.push(option);
    }
    let mut sheets = best.swap_remove(count);
    sheets.sort_by_key(|(c, r)| std::cmp::Reverse(c * r));
    sheets
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Sheet {
    pub size: [u32; 2],
    pub cols: u32,
    pub ids: Vec<String>,
}

/// Groups things by size, keeping alike placements together on a sheet.
pub(crate) fn plan(things: &[&Thing]) -> Result<Vec<Sheet>, SpriteError> {
    let mut sheets = Vec::new();
    let sizes: BTreeSet<_> = things.iter().map(|t| t.size).collect();
    for size in sizes {
        let mut group: Vec<_> = things.iter().filter(|t| t.size == size).collect();
        group.sort_by_key(|t| t.placement.as_str());
        let mut rest = group.as_slice();
        for (cols, rows) in split(group.len(), grids(size)?) {
            let (take, after) = rest.split_at(cols * rows);
            rest = after;
            sheets.push(Sheet {
                size,
                cols: cols as u32,
                ids: take.iter().map(|t| t.id.clone()).collect(),
            });
        }
    }
    Ok(sheets)
}

/// Icons are all one tile, and go on sheets of their own.
pub(crate) fn plan_icons(ids: &[String]) -> Result<Vec<Sheet>, SpriteError> {
    let size = [1, 1];
    let mut rest = ids;
    let sheets = split(ids.len(), grids(size)?)
        .into_iter()
        .map(|(cols, rows)| {
            let (take, after) = rest.split_at(cols * rows);
            rest = after;
            Sheet {
                size,
                cols: cols as u32,
                ids: take.to_vec(),
            }
        })
        .collect();
    Ok(sheets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_prefers_few_sheets_and_no_loners() -> Result<(), SpriteError> {
        let square = grids([1, 1])?;
        assert_eq!(split(0, square), []);
        assert_eq!(split(9, square), [(3, 3)]);
        assert_eq!(
            split(10, square).iter().map(|(c, r)| c * r).sum::<usize>(),
            10
        );
        assert!(split(10, square).iter().all(|(c, r)| c * r > 1));
        Ok(())
    }

    #[test]
    fn icons_fill_their_sheets() -> Result<(), SpriteError> {
        let ids: Vec<String> = (0..11).map(|i| i.to_string()).collect();
        let sheets = plan_icons(&ids)?;
        let placed: Vec<&String> = sheets.iter().flat_map(|sheet| &sheet.ids).collect();
        assert_eq!(placed, ids.iter().collect::<Vec<_>>());
        for sheet in sheets {
            assert_eq!(sheet.ids.len() % sheet.cols as usize, 0);
        }
        Ok(())
    }

    #[test]
    fn unknown_sizes_are_errors() {
        assert!(grids([4, 4]).is_err());
    }
}
