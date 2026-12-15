//! Character sets of the fonts PDF readers use.

/// The WinAnsi code for a letter, the encoding simple fonts mostly use.
pub(crate) fn win_ansi(c: char) -> Option<u32> {
    const HIGH: [(char, u32); 27] = [
        ('€', 0x80), ('‚', 0x82), ('ƒ', 0x83), ('„', 0x84), ('…', 0x85), ('†', 0x86), ('‡', 0x87), ('ˆ', 0x88),
        ('‰', 0x89), ('Š', 0x8A), ('‹', 0x8B), ('Œ', 0x8C), ('Ž', 0x8E), ('‘', 0x91), ('’', 0x92), ('“', 0x93),
        ('”', 0x94), ('•', 0x95), ('–', 0x96), ('—', 0x97), ('˜', 0x98), ('™', 0x99), ('š', 0x9A), ('›', 0x9B),
        ('œ', 0x9C), ('ž', 0x9E), ('Ÿ', 0x9F),
    ];
    let u = u32::from(c);
    match u {
        0x20..=0x7E | 0xA0..=0xFF => Some(u),
        _ => HIGH.iter().find(|(h, _)| *h == c).map(|(_, k)| *k),
    }
}
