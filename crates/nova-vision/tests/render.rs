//! Drawing a scene. Without anything that can draw, which is so on some
//! computers that only run tests, there is nothing to be tested.

mod common;

use nova_vision::{Camera, Renderer, Scene};

const SIZE: [u32; 2] = [400, 300];
const BACKGROUND: [f32; 3] = [0.0, 0.2, 1.0];

struct Card {
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl Card {
    fn new() -> Option<Self> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
        let device = pollster::block_on(adapter.request_device(&Default::default()));
        let (device, queue) = device.unwrap();
        Some(Card { device, queue })
    }

    /// The colors of a picture, one row after the other.
    fn read(&self, picture: &wgpu::Texture) -> Vec<[u8; 4]> {
        let row = (picture.width() * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * picture.height()),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let into = wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        };
        encoder.copy_texture_to_buffer(picture.as_image_copy(), into, picture.size());
        self.queue.submit([encoder.finish()]);
        buffer.map_async(wgpu::MapMode::Read, .., |result| result.unwrap());
        let wait = wgpu::PollType::wait_indefinitely();
        self.device.poll(wait).unwrap();
        let bytes = buffer.get_mapped_range(..).unwrap();
        let rows = bytes.chunks(row as usize);
        let width = picture.width() as usize;
        rows.flat_map(|row| &row.as_chunks::<4>().0[..width])
            .copied()
            .collect()
    }
}

/// Whether a color is that of the background.
fn is_background([red, green, blue, _]: [u8; 4]) -> bool {
    red < 5 && green.abs_diff(51) < 5 && blue > 250
}

fn is_green([red, green, blue, _]: [u8; 4]) -> bool {
    green > red.saturating_add(20) && green > blue.saturating_add(10)
}

fn is_grey([red, green, blue, _]: [u8; 4]) -> bool {
    red.abs_diff(blue) < 40 && red.abs_diff(green) < 30
}

#[test]
fn a_board_is_drawn_with_its_hole_and_its_parts() {
    let Some(card) = Card::new() else {
        println!("there is nothing to draw with");
        return;
    };
    let scene = Scene::new(&common::look(), Vec::new(), |_| None);
    let mut renderer = Renderer::new(&card.device, &scene).unwrap();
    let mut camera = Camera::front();
    let size = SIZE.map(|side| side as f32);
    camera.fit(&scene.bounds().unwrap(), size);
    let mut draw = |with_parts, size: [u32; 2]| {
        let (device, queue) = (&card.device, &card.queue);
        let (_, is_new) = renderer.draw(device, queue, &camera, size, BACKGROUND, with_parts);
        let picture = renderer.picture().unwrap();
        assert_eq!([picture.width(), picture.height()], size);
        (card.read(picture), is_new)
    };
    let color = |colors: &[[u8; 4]], place: [f32; 3]| {
        let [x, y] = camera.seen(place, size).unwrap();
        colors[y as usize * SIZE[0] as usize + x as usize]
    };

    let (with, is_new) = draw(true, SIZE);
    assert!(is_new);
    assert!(is_background(with[0]), "{:?}", with[0]);
    let hole = color(&with, [0.0, 0.0, 0.0]);
    assert!(is_background(hole), "{hole:?}");
    let mask = color(&with, [15.0, 5.0, 0.8]);
    assert!(is_green(mask), "{mask:?}");
    let part = color(&with, [-10.0, 5.0, 0.8]);
    assert!(is_grey(part) && !is_green(part), "{part:?}");

    // Without parts, what is below them is seen, in the same picture.
    let (without, is_new) = draw(false, SIZE);
    assert!(!is_new);
    let below = color(&without, [-10.0, 5.0, 0.8]);
    assert!(is_green(below), "{below:?}");
    let [red, green, blue, _] = color(&without, [-10.0, 7.0, 0.8]);
    assert!(
        red > 150 && green > 100 && blue < green,
        "copper is {red} {green} {blue}"
    );

    let (_, is_new) = draw(true, [64, 48]);
    assert!(is_new);
}
