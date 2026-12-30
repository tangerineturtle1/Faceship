//! Phone backend. The launcher lowers every text section to portable operations.
//! The game process runs them without mapping any player-supplied bytes as native code.
//! Complex instructions share the same implementation as mod code.
use super::{Next, Program, conditional, goto, step};
use sb4_dol::Dol;
use sb4_ppc::{Ins, Op};
use sb4_recomp::{Config, RegionMap};
use sb4_runtime::{Cpu, GuestFn, Interpreter, Mem};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::{
    OnceLock,
    atomic::{AtomicU8, Ordering},
};

const MAPS: [&str; 4] = [
    include_str!("../../../game/regions/SB4E01.map"),
    include_str!("../../../game/regions/SB4P01.map"),
    include_str!("../../../game/regions/SB4J01.map"),
    include_str!("../../../game/regions/SB4W01.map"),
];
const CONFIG: &str = include_str!("../../../game/sb4.cfg");
const MAGIC: &[u8; 8] = b"FSBC\x01\0\0\0";
const IMAGE: &str = "sys/faceship.fbc";
static REGION: OnceLock<RegionMap> = OnceLock::new();
static IMAGE_DATA: OnceLock<Executable> = OnceLock::new();

pub fn at(address: u32) -> u32 {
    REGION
        .get()
        .expect("region selected before hooks")
        .to(address)
        .expect("mapped hook address")
}
pub fn game_id() -> &'static str {
    REGION.get().map_or("unknown", |m| m.game.as_str())
}

fn identify(data: &[u8], id: &[u8]) -> Result<RegionMap, String> {
    let hash = format!("{:x}", Sha256::digest(data));
    for source in MAPS {
        let map = RegionMap::parse(source)?;
        if map.game.as_bytes() == id && map.sha256 == hash {
            return Ok(map);
        }
    }
    Err("Game program and region must match a supported, unmodified disc. Apply mods after building.".into())
}

fn read_source(root: &Path) -> Result<(RegionMap, Dol), String> {
    use std::io::Read;
    let mut id = [0; 6];
    std::fs::File::open(root.join("sys/boot.bin"))
        .and_then(|mut f| f.read_exact(&mut id))
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    std::fs::File::open(root.join("sys/main.dol"))
        .and_then(|f| f.take(16 << 20).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    let map = identify(&bytes, &id)?;
    Ok((map, Dol::parse(bytes).map_err(|e| e.to_string())?))
}

// The stream has one slot per source word, including the second half of a fused
// load. Indirect jumps may enter either slot. Register numbers and operands are
// precomputed, including the absolute destinations of direct branches.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Inst {
    Const(u8, u32),
    Pair(u8, u32),
    Add(u8, u8, u32),
    Or(u8, u8, u32),
    Load(u8, u8, u32),
    Store(u8, u8, u32),
    Jump(u32),
    Call(u32),
    Return,
    Compare(u8, u8, u32),
    CompareUnsigned(u8, u8, u32),
    IfSet(u8, u8, u32),
    IfClear(u8, u8, u32),
    LoadByte(u8, u8, u32),
    StoreByte(u8, u8, u32),
    LoadHalf(u8, u8, u32),
    Other(Op, u32),
}
impl Inst {
    fn lower(i: Ins, next: Option<Ins>) -> Self {
        let (d, a, s) = (i.d() as u8, i.a() as u8, i.simm() as u32);
        match i.op {
            Op::Addis if a == 0 => {
                let hi = s << 16;
                if let Some(n) = next.filter(|n| n.d() == i.d() && n.a() == i.d()) {
                    if n.op == Op::Ori {
                        return Self::Pair(d, hi | n.uimm());
                    }
                    if n.op == Op::Addi && d != 0 {
                        return Self::Pair(d, hi.wrapping_add(n.simm() as u32));
                    }
                }
                Self::Const(d, hi)
            }
            Op::Addi if a == 0 => Self::Const(d, s),
            Op::Addi => Self::Add(d, a, s),
            Op::Addis => Self::Add(d, a, s << 16),
            Op::Ori => Self::Or(a, d, i.uimm()),
            Op::Or if i.d() == i.b() && !i.rc() => Self::Or(a, d, 0),
            Op::Cmpi => Self::Compare(i.crfd() as u8, a, s),
            Op::Cmpli => Self::CompareUnsigned(i.crfd() as u8, a, i.uimm()),
            Op::Lbz if a != 0 => Self::LoadByte(d, a, s),
            Op::Stb if a != 0 => Self::StoreByte(d, a, s),
            Op::Lhz if a != 0 => Self::LoadHalf(d, a, s),
            // Only CR tests without a count-register side effect or link.
            Op::Bc if !i.lk() && i.bo() & 20 == 4 => {
                let field = (i.bi() / 4) as u8;
                let mask = 8 >> (i.bi() & 3);
                let target = i.branch_target().unwrap();
                if i.bo() & 8 != 0 {
                    Self::IfSet(field, mask, target)
                } else {
                    Self::IfClear(field, mask, target)
                }
            }
            Op::Lwz if a != 0 => Self::Load(d, a, s),
            Op::Stw if a != 0 => Self::Store(d, a, s),
            Op::B if i.lk() => Self::Call(i.branch_target().unwrap()),
            Op::B => Self::Jump(i.branch_target().unwrap()),
            Op::Bclr if i.bo() & 20 == 20 && !i.lk() => Self::Return,
            op => Self::Other(op, i.code),
        }
    }

    fn encode(self) -> [u8; 8] {
        let (kind, d, a, value) = match self {
            Inst::Const(d, v) => (0, d, 0, v),
            Inst::Pair(d, v) => (1, d, 0, v),
            Inst::Add(d, a, v) => (2, d, a, v),
            Inst::Or(d, a, v) => (3, d, a, v),
            Inst::Load(d, a, v) => (4, d, a, v),
            Inst::Store(d, a, v) => (5, d, a, v),
            Inst::Jump(v) => (6, 0, 0, v),
            Inst::Call(v) => (7, 0, 0, v),
            Inst::Return => (8, 0, 0, 0),
            Inst::Compare(d, a, v) => (9, d, a, v),
            Inst::CompareUnsigned(d, a, v) => (10, d, a, v),
            Inst::IfSet(d, a, v) => (11, d, a, v),
            Inst::IfClear(d, a, v) => (12, d, a, v),
            Inst::LoadByte(d, a, v) => (13, d, a, v),
            Inst::StoreByte(d, a, v) => (14, d, a, v),
            Inst::LoadHalf(d, a, v) => (15, d, a, v),
            Inst::Other(op, v) => (16 + op as u16, 0, 0, v),
        };
        let [l, h] = kind.to_le_bytes();
        let [b, c, e, f] = value.to_le_bytes();
        [l, h, d, a, b, c, e, f]
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let [lo, hi, d, a, b, c, e, f]: [u8; 8] = bytes.try_into().ok()?;
        if d >= 32 || a >= 32 {
            return None;
        }
        let v = u32::from_le_bytes([b, c, e, f]);
        Some(match u16::from_le_bytes([lo, hi]) {
            0 => Self::Const(d, v),
            1 => Self::Pair(d, v),
            2 => Self::Add(d, a, v),
            3 => Self::Or(d, a, v),
            4 => Self::Load(d, a, v),
            5 => Self::Store(d, a, v),
            6 => Self::Jump(v),
            7 => Self::Call(v),
            8 => Self::Return,
            9 => Self::Compare(d, a, v),
            10 => Self::CompareUnsigned(d, a, v),
            11 => Self::IfSet(d, a, v),
            12 => Self::IfClear(d, a, v),
            13 => Self::LoadByte(d, a, v),
            14 => Self::StoreByte(d, a, v),
            15 => Self::LoadHalf(d, a, v),
            index if index >= 16 => Self::Other(*Op::ALL.get(index as usize - 16)?, v),
            _ => return None,
        })
    }
}
fn stream(dol: &Dol) -> impl Iterator<Item = Inst> + '_ {
    dol.text_sections().flat_map(|s| {
        let mut words = dol.words(s).map(|(pc, w)| Ins::new(w, pc)).peekable();
        std::iter::from_fn(move || Some(Inst::lower(words.next()?, words.peek().copied())))
    })
}

/// Called in the staging directory before the launcher commits an extraction.
pub fn build(root: &Path) -> Result<usize, String> {
    use std::io::Write;
    let (map, dol) = read_source(root)?;
    let mut file = std::io::BufWriter::new(
        std::fs::File::create_new(root.join(IMAGE)).map_err(|e| e.to_string())?,
    );
    let mut count = 0;
    let mut emit = || -> std::io::Result<()> {
        file.write_all(MAGIC)?;
        file.write_all(map.sha256.as_bytes())?;
        for inst in stream(&dol) {
            file.write_all(&inst.encode())?;
            count += 1;
        }
        file.flush()
    };
    emit().map_err(|e| e.to_string())?;
    Ok(count)
}

struct Executable {
    base: u32,
    ops: Vec<Option<Inst>>,
    // One bit per instruction. Invalidating unrelated data must never turn
    // off the compiled path for the rest of the game.
    dirty: Vec<AtomicU8>,
    program: Program,
}

impl Executable {
    fn changed(&self, index: usize) {
        self.dirty[index / 8].fetch_or(1 << (index % 8), Ordering::Release);
        // The preceding slot may have fused this word, even across cache lines.
        if index > 0 && matches!(self.ops[index - 1], Some(Inst::Pair(..))) {
            let prev = index - 1;
            self.dirty[prev / 8].fetch_or(1 << (prev % 8), Ordering::Release);
        }
    }
    fn compiled(&self, index: usize) -> Option<Inst> {
        let op = (*self.ops.get(index)?)?;
        (self.dirty[index / 8].load(Ordering::Acquire) & (1 << (index % 8)) == 0).then_some(op)
    }
    fn check(&self, mem: Mem, first: u32, limit: u32) {
        for (start, bytes) in &self.program.text {
            let low = first.max(*start);
            let high = limit.min(*start + bytes.len() as u32);
            if low >= high {
                continue;
            }
            let old = &bytes[(low - start) as usize..(high - start) as usize];
            let Some(now) = mem.bytes(low, high - low) else {
                continue;
            };
            if now == old {
                continue;
            }
            for (i, (then, now)) in old
                .as_chunks::<4>()
                .0
                .iter()
                .zip(now.as_chunks::<4>().0)
                .enumerate()
            {
                if then != now {
                    self.changed(((low - self.base) / 4) as usize + i);
                }
            }
        }
    }
}

// App files can be replaced via USB. Validate operations independently of
// their header and fall back to lowering the source for an absent or stale
// image. Never allocate an extra copy of the whole image in phone memory.
fn load(
    dol: &Dol,
    map: &RegionMap,
    mut file: Option<impl std::io::Read>,
    base: u32,
    ops: &mut [Option<Inst>],
) -> bool {
    let mut header = [0u8; 72];
    let mut valid = file
        .as_mut()
        .is_some_and(|f| f.read_exact(&mut header).is_ok())
        && header.starts_with(MAGIC)
        && header[8..] == *map.sha256.as_bytes();
    let mut source = stream(dol);
    let mut slot = [0; 8];
    for section in dol.text_sections() {
        for (pc, _) in dol.words(section) {
            let expected = source.next().unwrap();
            let decoded = if valid {
                file.as_mut()
                    .and_then(|f| f.read_exact(&mut slot).ok())
                    .and_then(|_| Inst::decode(&slot))
            } else {
                None
            };
            // Reject noncanonical padding too, even if it decodes to the same operation.
            valid = valid && decoded == Some(expected) && slot == expected.encode();
            ops[((pc - base) / 4) as usize] = Some(decoded.filter(|_| valid).unwrap_or(expected));
        }
    }
    valid && file.is_some_and(|mut f| matches!(f.read(&mut slot), Ok(0)))
}

/// Read the same bytes that will be loaded into guest memory. This avoids a
/// separate check and use of the program in external storage.
pub fn prepare(root: &Path) -> Result<Dol, String> {
    let (map, dol) = read_source(root)?;
    let config = Config::parse(CONFIG)?.moved(&map)?;
    let cache = std::fs::File::open(root.join(IMAGE))
        .ok()
        .map(std::io::BufReader::new);
    let base = dol
        .text_sections()
        .map(|s| s.address)
        .min()
        .ok_or("No code sections")?;
    let end = dol.text_sections().map(|s| s.end()).max().unwrap();
    if end - base > 24 << 20 || !Mem::is_ram(base, end - base) {
        return Err("Invalid code bounds".into());
    }
    let mut ops = vec![None; ((end - base) / 4) as usize];
    let verified = load(&dol, &map, cache, base, &mut ops);
    let dirty = (0..ops.len().div_ceil(8))
        .map(|_| AtomicU8::new(0))
        .collect();
    eprintln!(
        "[builder] {} {} instructions for {}",
        if verified { "verified" } else { "compiled" },
        ops.iter().flatten().count(),
        map.game
    );
    let program = Program {
        functions: &[],
        code: &[],
        text: dol
            .text_sections()
            .map(|s| (s.address, dol.section_bytes(s).to_vec()))
            .collect(),
        noreturn: config.noreturn.into_iter().collect::<Vec<_>>().leak(),
        idle: config.idle.into_iter().collect::<Vec<_>>().leak(),
    };
    REGION.set(map).map_err(|_| "Region already selected")?;
    IMAGE_DATA
        .set(Executable {
            base,
            ops,
            program,
            dirty,
        })
        .map_err(|_| "Program already installed")?;
    Ok(dol)
}

pub fn install(mem: Mem, functions: &[(u32, GuestFn)], modified: bool) {
    sb4_runtime::install_functions(functions);
    if modified {
        IMAGE_DATA.get().unwrap().check(mem, 0, u32::MAX);
    }
    sb4_runtime::install_interpreter(Interpreter {
        run,
        icbi: |c, addr| {
            let start = (addr & 0x3fff_ffe0) | 0x8000_0000;
            IMAGE_DATA.get().unwrap().check(c.mem, start, start + 32);
        },
    });
}

#[inline(always)]
fn execute(c: &mut Cpu, program: &Program, pc: u32, op: Inst) -> Next {
    match op {
        Inst::Const(d, v) => c.r[d as usize] = v,
        Inst::Pair(d, v) => {
            c.r[d as usize] = v;
            return Next::At(pc + 8);
        }
        Inst::Add(d, a, v) => c.r[d as usize] = c.r[a as usize].wrapping_add(v),
        Inst::Or(d, a, v) => c.r[d as usize] = c.r[a as usize] | v,
        Inst::Load(d, a, v) => c.r[d as usize] = c.mem.r32(c.r[a as usize].wrapping_add(v)),
        Inst::Store(d, a, v) => c.mem.w32(c.r[a as usize].wrapping_add(v), c.r[d as usize]),
        Inst::LoadByte(d, a, v) => {
            c.r[d as usize] = c.mem.r8(c.r[a as usize].wrapping_add(v)) as u32
        }
        Inst::LoadHalf(d, a, v) => {
            c.r[d as usize] = c.mem.r16(c.r[a as usize].wrapping_add(v)) as u32
        }
        Inst::StoreByte(d, a, v) => c
            .mem
            .w8(c.r[a as usize].wrapping_add(v), c.r[d as usize] as u8),
        Inst::Compare(field, a, v) => {
            c.cr[field as usize] = c.cmps(c.r[a as usize] as i32, v as i32)
        }
        Inst::CompareUnsigned(field, a, v) => c.cr[field as usize] = c.cmpu(c.r[a as usize], v),
        Inst::IfSet(field, mask, target) => {
            if c.cr[field as usize] & mask != 0 {
                return goto(c, program, target, pc);
            }
        }
        Inst::IfClear(field, mask, target) => {
            if c.cr[field as usize] & mask == 0 {
                return goto(c, program, target, pc);
            }
        }
        Inst::Return => return Next::Return,
        Inst::Jump(target) => return goto(c, program, target, pc),
        Inst::Call(target) => {
            super::call(c, target, pc + 4);
            if program.noreturn.binary_search(&target).is_ok() {
                return Next::Return;
            }
        }
        Inst::Other(op, code) => {
            let ins = Ins { addr: pc, op, code };
            return match op {
                Op::Bc | Op::Bclr | Op::Bcctr => conditional(c, program, &ins),
                _ => step(c, program, &ins),
            };
        }
    }
    Next::On
}

pub fn run(c: &mut Cpu, entry: u32) {
    let image = IMAGE_DATA.get().expect("installed");
    let program = &image.program;
    let mut pc = entry;
    loop {
        let index = (pc.wrapping_sub(image.base) / 4) as usize;
        let next = if pc & 3 != 0 {
            c.unknown_function(pc);
            return;
        } else if let Some(op) = image.compiled(index) {
            // All compiled slots were checked to lie in RAM at load time.
            execute(c, program, pc, op)
        } else if Mem::is_ram(pc, 4) {
            step(c, program, &Ins::new(c.mem.r32(pc), pc))
        } else {
            c.unknown_function(pc);
            return;
        };
        match next {
            Next::On => pc = pc.wrapping_add(4),
            Next::At(t) => pc = t,
            Next::Return => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BASE: u32 = 0x8000_4000;

    #[test]
    fn common_mobile_ops_agree_with_the_reference() {
        let p = Program {
            functions: &[],
            code: &[],
            idle: &[],
            noreturn: &[],
            text: vec![],
        };
        let mut reference = Cpu::new(Mem::new());
        let mut compiled = Cpu::new(Mem::new());
        let destination = |n: Next| match n {
            Next::On => BASE + 4,
            Next::At(t) => t,
            Next::Return => 0,
        };
        for control in 0..16 {
            for word in [
                0x2c03ffff, 0x2803ffff, 0x4182000c, 0x4082000c, 0x88640002, 0xa0640002, 0x98640002,
                0x7c651b78, 0x7c651b79,
            ] {
                for cpu in [&mut reference, &mut compiled] {
                    cpu.r[3] = 0xdeadbeef;
                    cpu.r[4] = BASE;
                    cpu.cr[0] = control;
                    cpu.mem.w32(BASE, 0x12345678);
                }
                let ins = Ins::new(word, BASE);
                let op = Inst::lower(ins, None);
                assert_eq!(Inst::decode(&op.encode()), Some(op));
                let expected = step(&mut reference, &p, &ins);
                let got = execute(&mut compiled, &p, BASE, op);
                assert_eq!(destination(got), destination(expected), "{op:?}");
                assert_eq!(compiled.r, reference.r);
                assert_eq!(compiled.cr, reference.cr);
                assert_eq!(compiled.mem.r32(BASE), reference.mem.r32(BASE));
            }
        }
    }

    fn sample() -> Dol {
        let mut bytes = vec![0u8; 0x100];
        for (offset, v) in [(0, 0x100), (0x48, BASE), (0x90, 16), (0xe0, BASE)] {
            bytes[offset..offset + 4].copy_from_slice(&v.to_be_bytes());
        }
        // Build a constant, add -1, return.
        for v in [0x3c60_1234u32, 0x6063_5678, 0x3863_ffff, 0x4e80_0020] {
            bytes.extend_from_slice(&v.to_be_bytes());
        }
        Dol::parse(bytes).unwrap()
    }

    #[test]
    fn all_regions_map_the_runtime_calls() {
        for source in MAPS {
            let map = RegionMap::parse(source).unwrap();
            let config = Config::parse(CONFIG).unwrap();
            let moved = config.moved(&map).unwrap();
            assert_eq!(config.hooks.len(), moved.hooks.len());
            assert!(map.to(0x805b_9ea0).is_some() && map.to(0x805b_4670).is_some());
            assert!(identify(b"not a program", map.game.as_bytes()).is_err());
        }
    }

    #[test]
    fn compiled_slots_keep_indirect_entries_and_do_not_trust_images() {
        let dol = sample();
        let map = RegionMap::parse(MAPS[0]).unwrap();
        let compiled: Vec<_> = stream(&dol).collect();
        assert_eq!(
            compiled,
            [
                Inst::Pair(3, 0x12345678),
                Inst::Or(3, 3, 0x5678),
                Inst::Add(3, 3, u32::MAX),
                Inst::Return
            ]
        );
        let mut good = MAGIC.to_vec();
        good.extend_from_slice(map.sha256.as_bytes());
        for inst in &compiled {
            good.extend_from_slice(&inst.encode());
        }
        for i in [
            0,
            12,
            72,
            74,
            76,
            good.len() - 1,
            good.len(),
            good.len() + 1,
            good.len() + 2,
        ] {
            let mut bytes = good.clone();
            if i < good.len() {
                bytes[i] ^= 255;
            } else if i == good.len() + 1 {
                bytes.pop();
            } else if i == good.len() + 2 {
                bytes.push(0);
            }
            let mut ops = [None; 4];
            assert_eq!(
                load(&dol, &map, Some(bytes.as_slice()), BASE, &mut ops),
                i == good.len()
            );
            assert!(ops.iter().flatten().eq(compiled.iter()));
        }
        assert!(Inst::decode(&[255; 8]).is_none());
        for op in Op::ALL {
            let op = Inst::Other(*op, 123);
            assert_eq!(Inst::decode(&op.encode()), Some(op));
        }
    }

    #[test]
    fn block_change_invalidates_only_that_word_and_a_fused_predecessor() {
        let mem = Mem::new();
        let mut image = Executable {
            base: BASE,
            ops: vec![Some(Inst::Return); 16],
            dirty: vec![AtomicU8::new(0), AtomicU8::new(0)],
            program: Program {
                functions: &[],
                code: &[],
                noreturn: &[],
                idle: &[],
                text: vec![(BASE, vec![0; 64])],
            },
        };
        image.ops[7] = Some(Inst::Pair(1, 42));
        image.check(mem, BASE, BASE + 64);
        assert!(image.compiled(7).is_some());
        mem.w32(BASE + 32, 1);
        image.check(mem, BASE + 32, BASE + 64);
        for i in 0..16 {
            assert_eq!(image.compiled(i).is_none(), matches!(i, 7 | 8));
        }
        assert_eq!(image.compiled(16), None);
    }

    #[test]
    fn branch_targets_and_signed_immediates_are_resolved_at_compile_time() {
        let lower = |w| Inst::lower(Ins::new(w, BASE), None);
        assert_eq!(lower(0x48000005), Inst::Call(BASE + 4));
        assert_eq!(lower(0x4bfffffc), Inst::Jump(BASE - 4));
        assert_eq!(lower(0x38608000), Inst::Const(3, 0xffff8000));
        assert_eq!(lower(0x8064fff8), Inst::Load(3, 4, 0xfffffff8));
        assert_eq!(lower(0x90640008), Inst::Store(3, 4, 8));
        assert_eq!(
            Inst::lower(
                Ins::new(0x3c001234, BASE),
                Some(Ins::new(0x38000010, BASE + 4))
            ),
            Inst::Const(0, 0x12340000)
        );
    }
}
