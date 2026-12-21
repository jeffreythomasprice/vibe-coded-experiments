//! Places images on pages.

use std::collections::BTreeMap;

use atlas::Region;
use etagere::{AtlasAllocator, size2};
use image::RgbaImage;

use crate::PackError;

pub struct Item {
    pub name: String,
    pub image: RgbaImage,
}

pub struct Packed {
    pub pages: Vec<RgbaImage>,
    pub regions: BTreeMap<String, Region>,
}

/// Packs `items` onto pages at most `page_size` square. Each image is surrounded by
/// `padding` pixels repeating its edges, so sampling near a border stays on the image.
pub fn pack(mut items: Vec<Item>, page_size: u32, padding: u32) -> Result<Packed, PackError> {
    // Tallest first packs shelves well; the name makes the order total.
    items.sort_by(|a, b| {
        let key = |item: &Item| (item.image.height(), item.image.width());
        key(b).cmp(&key(a)).then_with(|| a.name.cmp(&b.name))
    });

    let side = page_size as i32;
    let mut allocators: Vec<AtlasAllocator> = Vec::new();
    let mut pages: Vec<RgbaImage> = Vec::new();
    let mut used_heights: Vec<u32> = Vec::new();
    let mut regions = BTreeMap::new();
    for Item { name, image } in items {
        let (w, h) = image.dimensions();
        let too_large = || PackError::TooLarge {
            name: name.clone(),
            width: w,
            height: h,
            page_size,
        };
        let (padded_w, padded_h) = (w + 2 * padding, h + 2 * padding);
        if padded_w > page_size || padded_h > page_size {
            return Err(too_large());
        }
        let size = size2(padded_w as i32, padded_h as i32);
        let existing = allocators
            .iter_mut()
            .enumerate()
            .find_map(|(page, allocator)| Some((page, allocator.allocate(size)?)));
        let (page, allocation) = match existing {
            Some(found) => found,
            None => {
                let mut allocator = AtlasAllocator::new(size2(side, side));
                let allocation = allocator.allocate(size).ok_or_else(too_large)?;
                allocators.push(allocator);
                pages.push(RgbaImage::new(page_size, page_size));
                used_heights.push(0);
                (pages.len() - 1, allocation)
            }
        };

        let left = allocation.rectangle.min.x as u32;
        let top = allocation.rectangle.min.y as u32;
        for y in 0..padded_h {
            for x in 0..padded_w {
                let source_x = x.saturating_sub(padding).min(w - 1);
                let source_y = y.saturating_sub(padding).min(h - 1);
                pages[page].put_pixel(left + x, top + y, *image.get_pixel(source_x, source_y));
            }
        }
        used_heights[page] = used_heights[page].max(top + padded_h);
        let region = Region {
            page: page as u32,
            x: left + padding,
            y: top + padding,
            w,
            h,
        };
        if regions.insert(name.clone(), region).is_some() {
            return Err(PackError::Duplicate(name));
        }
    }

    // Drop the unused bottom of each page: less to download and to upload.
    for (page, used) in pages.iter_mut().zip(used_heights) {
        let height = used.next_multiple_of(4).min(page_size);
        *page = image::imageops::crop_imm(page, 0, 0, page_size, height).to_image();
    }
    Ok(Packed { pages, regions })
}

#[cfg(test)]
mod tests {
    use image::Rgba;

    use super::*;

    fn items(count: u32, w: u32, h: u32) -> Vec<Item> {
        (0..count)
            .map(|i| Item {
                name: format!("item{i}"),
                image: RgbaImage::from_fn(w, h, |x, y| Rgba([i as u8, x as u8, y as u8, 255])),
            })
            .collect()
    }

    #[test]
    fn regions_fit_and_do_not_overlap() -> Result<(), PackError> {
        let packed = pack(items(40, 30, 14), 128, 1)?;
        assert!(packed.pages.len() > 1, "should overflow onto more pages");
        let all: Vec<_> = packed.regions.values().collect();
        for (i, a) in all.iter().enumerate() {
            let page = &packed.pages[a.page as usize];
            assert!(a.x + a.w < page.width() && a.y + a.h < page.height());
            for b in &all[i + 1..] {
                let apart = a.page != b.page
                    || a.x + a.w < b.x
                    || b.x + b.w < a.x
                    || a.y + a.h < b.y
                    || b.y + b.h < a.y;
                assert!(apart, "{a:?} overlaps {b:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn padding_repeats_the_edges() -> Result<(), PackError> {
        let packed = pack(items(1, 3, 2), 16, 1)?;
        let region = packed.regions["item0"];
        let page = &packed.pages[0];
        let at = |x, y| *page.get_pixel(x, y);
        assert_eq!(at(region.x - 1, region.y - 1), at(region.x, region.y));
        assert_eq!(
            at(region.x + region.w, region.y + region.h),
            at(region.x + region.w - 1, region.y + region.h - 1)
        );
        Ok(())
    }

    #[test]
    fn is_deterministic() -> Result<(), PackError> {
        let first = pack(items(30, 9, 17), 64, 1)?;
        let second = pack(items(30, 9, 17), 64, 1)?;
        assert_eq!(first.regions, second.regions);
        assert_eq!(first.pages, second.pages);
        Ok(())
    }

    #[test]
    fn rejects_images_larger_than_a_page() {
        assert!(matches!(
            pack(items(1, 16, 16), 16, 1),
            Err(PackError::TooLarge { .. })
        ));
    }
}
