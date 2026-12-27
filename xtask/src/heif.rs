//! Writes HEIC and AVIF (ISO/IEC 23008-12). FFmpeg compresses their pictures but cannot write HEIC, nor turns,
//! tiles or colour profiles.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Hevc,
    Av1,
}

impl Codec {
    /// The kind of its pictures, the box that says how to read them, and the name of its files.
    fn names(self) -> [&'static [u8; 4]; 3] {
        match self {
            Self::Hevc => [b"hvc1", b"hvcC", b"heic"],
            Self::Av1 => [b"av01", b"av1C", b"avif"],
        }
    }

    fn alpha(self) -> &'static [u8] {
        match self {
            Self::Hevc => b"urn:mpeg:hevc:2015:auxid:1\0",
            Self::Av1 => b"urn:mpeg:mpegB:cicp:systems:auxiliary:alpha\0",
        }
    }
}

/// A compressed picture.
pub struct Coded {
    size: [u32; 2],
    bits: u8,
    /// The whole box that says how to read it.
    settings: Vec<u8>,
    data: Vec<u8>,
}

impl Coded {
    /// The first picture of a video with only one.
    pub fn from_mp4(video: &[u8], codec: Codec, size: [u32; 2], bits: u8) -> Option<Self> {
        let whole = |name: &[u8; 4]| {
            let start = video.windows(4).position(|part| part == name)? - 4;
            let length = u32::from_be_bytes(*video.get(start..)?.first_chunk()?);
            video.get(start..start + length as usize)
        };
        Some(Self {
            size,
            bits,
            settings: whole(codec.names()[1])?.to_vec(),
            data: whole(b"mdat")?.get(8..)?.to_vec(),
        })
    }
}

/// What a file has. Its picture is one, or several tiles in two columns.
#[derive(Default)]
pub struct Heif {
    pub tiles: Vec<Coded>,
    pub alpha: Option<Coded>,
    pub profile: Option<Vec<u8>>,
    /// How it was taken, as a TIFF without a picture.
    pub exif: Option<Vec<u8>>,
    /// Quarters of a turn to the left that make it upright.
    pub quarters_left: u8,
    /// The size of all the tiles together, once cut.
    pub size: [u32; 2],
}

impl Heif {
    pub fn of(picture: Coded) -> Self {
        Self {
            size: picture.size,
            tiles: vec![picture],
            ..Self::default()
        }
    }

    pub fn write(&self, codec: Codec) -> Vec<u8> {
        const GRID: u16 = 100;
        const ALPHA: u16 = 200;
        const EXIF: u16 = 300;
        let [kind, _, brand] = codec.names();
        let is_grid = self.tiles.len() > 1;
        let main = if is_grid { GRID } else { 1 };

        let mut properties = Vec::new();
        let mut count = 0;
        // Which of them each picture has, with the mark of those that cannot be ignored.
        let mut uses: Vec<(u16, Vec<u8>)> = Vec::new();
        let mut add = |content: Vec<u8>, needed: bool| {
            properties.extend(content);
            count += 1;
            count | if needed { 0x80 } else { 0 }
        };
        let colours = add(
            // The colours of sRGB, and every value used.
            boxed(b"colr", &[b"nclx", &[0, 1, 0, 13, 0, 6, 0x80]]),
            false,
        );
        let mut shared = vec![colours];
        if let Some(profile) = &self.profile {
            shared.push(add(boxed(b"colr", &[b"prof", profile]), false));
        }
        let mut turned = Vec::new();
        if self.quarters_left > 0 {
            turned.push(add(boxed(b"irot", &[&[self.quarters_left]]), true));
        }
        let mut items: Vec<(u16, &[u8; 4], &[u8])> = Vec::new();
        for (index, tile) in self.tiles.iter().enumerate() {
            let item = index as u16 + 1;
            let mut own = vec![
                add(tile.settings.clone(), true),
                add(extent(tile.size), false),
                add(depth(tile.bits, 3), false),
            ];
            own.extend(&shared);
            if !is_grid {
                own.extend(&turned);
            }
            uses.push((item, own));
            items.push((item, kind, &tile.data));
        }
        let mut grid = vec![0, 0, 1, 1];
        for side in self.size {
            grid.extend((side as u16).to_be_bytes());
        }
        if is_grid {
            let mut own = vec![add(extent(self.size), false), add(depth(8, 3), false)];
            own.extend(&shared);
            own.extend(&turned);
            uses.push((GRID, own));
            items.push((GRID, b"grid", &grid));
        }
        let mut links = Vec::new();
        if is_grid {
            let tiles: Vec<u8> = (1..=self.tiles.len() as u16)
                .flat_map(u16::to_be_bytes)
                .collect();
            let count = (self.tiles.len() as u16).to_be_bytes();
            links.extend(boxed(b"dimg", &[&GRID.to_be_bytes(), &count, &tiles]));
        }
        if let Some(alpha) = &self.alpha {
            let own = vec![
                add(alpha.settings.clone(), true),
                add(extent(alpha.size), false),
                add(depth(alpha.bits, 3), false),
                add(boxed(b"auxC", &[&[0; 4], codec.alpha()]), false),
            ];
            uses.push((ALPHA, own));
            items.push((ALPHA, kind, &alpha.data));
            let to = [ALPHA.to_be_bytes(), [0, 1], main.to_be_bytes()];
            links.extend(boxed(b"auxl", &[to.as_flattened()]));
        }

        // The first four bytes say how far the values are.
        let exif = self.exif.as_ref().map(|exif| [&[0; 4], &exif[..]].concat());
        if let Some(exif) = &exif {
            items.push((EXIF, b"Exif", exif));
            let to = [EXIF.to_be_bytes(), [0, 1], main.to_be_bytes()];
            links.extend(boxed(b"cdsc", &[to.as_flattened()]));
        }

        let start = boxed(b"ftyp", &[brand, &[0; 4], b"mif1", b"miaf", brand]);
        // The places are known when the length of what goes before the data is, and it does not depend on them.
        let before = |data: u32| {
            let mut places = vec![0, 0, 0, 0, 0x44, 0];
            places.extend((items.len() as u16).to_be_bytes());
            let mut place = data;
            for (item, _, bytes) in &items {
                places.extend(item.to_be_bytes());
                places.extend([0, 0, 0, 1]);
                places.extend(place.to_be_bytes());
                places.extend((bytes.len() as u32).to_be_bytes());
                place += bytes.len() as u32;
            }
            let mut list = vec![0; 4];
            list.extend((items.len() as u16).to_be_bytes());
            for (item, kind, _) in &items {
                let hidden = u8::from(*item != main);
                let content = [
                    &[2, 0, 0, hidden][..],
                    &item.to_be_bytes(),
                    &[0; 2],
                    *kind,
                    &[0],
                ];
                list.extend(boxed(b"infe", &content));
            }
            let mut has = vec![0; 4];
            has.extend((uses.len() as u32).to_be_bytes());
            for (item, own) in &uses {
                has.extend(item.to_be_bytes());
                has.push(own.len() as u8);
                has.extend(own);
            }
            let mut content = vec![0; 4];
            content.extend(boxed(b"hdlr", &[&[0; 8], b"pict", &[0; 13]]));
            content.extend(boxed(b"pitm", &[&[0; 4], &main.to_be_bytes()]));
            content.extend(boxed(b"iloc", &[&places]));
            content.extend(boxed(b"iinf", &[&list]));
            if !links.is_empty() {
                content.extend(boxed(b"iref", &[&[0; 4], &links]));
            }
            let all = [boxed(b"ipco", &[&properties]), boxed(b"ipma", &[&has])].concat();
            content.extend(boxed(b"iprp", &[&all]));
            [start.clone(), boxed(b"meta", &[&content])].concat()
        };
        const HEADER: usize = 8;
        let mut file = before((before(0).len() + HEADER) as u32);
        let data: Vec<_> = items.iter().map(|(.., bytes)| *bytes).collect();
        file.extend(boxed(b"mdat", &data));
        file
    }
}

fn boxed(name: &[u8; 4], content: &[&[u8]]) -> Vec<u8> {
    let length: usize = content.iter().map(|part| part.len()).sum();
    let mut bytes = (length as u32 + 8).to_be_bytes().to_vec();
    bytes.extend(name);
    content.iter().for_each(|part| bytes.extend(*part));
    bytes
}

/// The size of a picture.
fn extent([width, height]: [u32; 2]) -> Vec<u8> {
    boxed(
        b"ispe",
        &[&[0; 4], &width.to_be_bytes(), &height.to_be_bytes()],
    )
}

/// How many bits each channel has.
fn depth(bits: u8, channels: u8) -> Vec<u8> {
    let each = vec![bits; channels.into()];
    boxed(b"pixi", &[&[0, 0, 0, 0, channels], &each])
}
