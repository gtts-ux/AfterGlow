//! Side-effect-free SM83 disassembly for the debugger.

const REG: [&str; 8] = ["B", "C", "D", "E", "H", "L", "(HL)", "A"];
const PAIR: [&str; 4] = ["BC", "DE", "HL", "SP"];
const INDIRECT: [&str; 4] = ["(BC)", "(DE)", "(HL+)", "(HL-)"];
const STACK: [&str; 4] = ["BC", "DE", "HL", "AF"];
const CC: [&str; 4] = ["NZ", "Z", "NC", "C"];
const ALU: [&str; 8] = [
    "ADD A,", "ADC A,", "SUB ", "SBC A,", "AND ", "XOR ", "OR ", "CP ",
];
const MISC: [&str; 8] = ["RLCA", "RRCA", "RLA", "RRA", "DAA", "CPL", "SCF", "CCF"];
const SHIFT: [&str; 8] = ["RLC", "RRC", "RL", "RR", "SLA", "SRA", "SWAP", "SRL"];

fn extended(cb: u8) -> String {
    let y = ((cb >> 3) & 7) as usize;
    let r = REG[(cb & 7) as usize];
    match cb >> 6 {
        0 => format!("{} {r}", SHIFT[y]),
        1 => format!("BIT {y},{r}"),
        2 => format!("RES {y},{r}"),
        _ => format!("SET {y},{r}"),
    }
}

/// Decode bytes captured before execution, even after an MBC switch or RAM write.
pub fn disassemble_bytes(pc: u16, [op, b, hi]: [u8; 3]) -> (String, u16) {
    let word = u16::from_le_bytes([b, hi]);
    let rel = b as i8;
    let jr = pc.wrapping_add(2).wrapping_add_signed(rel as i16);
    let y = ((op >> 3) & 7) as usize;
    let z = (op & 7) as usize;
    let p = y / 2;
    let (text, len) = match op {
        0x00 => ("NOP".into(), 1),
        0x08 => (format!("LD (${word:04X}),SP"), 3),
        0x10 => ("STOP".into(), 2),
        0x18 => (format!("JR ${jr:04X}"), 2),
        0x20 | 0x28 | 0x30 | 0x38 => (format!("JR {},${jr:04X}", CC[y & 3]), 2),
        0x01..=0x3f => match z {
            1 if y & 1 == 0 => (format!("LD {},${word:04X}", PAIR[p]), 3),
            1 => (format!("ADD HL,{}", PAIR[p]), 1),
            2 if y & 1 == 0 => (format!("LD {},A", INDIRECT[p]), 1),
            2 => (format!("LD A,{}", INDIRECT[p]), 1),
            3 if y & 1 == 0 => (format!("INC {}", PAIR[p]), 1),
            3 => (format!("DEC {}", PAIR[p]), 1),
            4 => (format!("INC {}", REG[y]), 1),
            5 => (format!("DEC {}", REG[y]), 1),
            6 => (format!("LD {},${b:02X}", REG[y]), 2),
            _ => (MISC[y].into(), 1),
        },
        0x76 => ("HALT".into(), 1),
        0x40..=0x7f => (format!("LD {},{}", REG[y], REG[z]), 1),
        0x80..=0xbf => (format!("{}{}", ALU[y], REG[z]), 1),
        0xc0 | 0xc8 | 0xd0 | 0xd8 => (format!("RET {}", CC[y]), 1),
        0xc1 | 0xd1 | 0xe1 | 0xf1 => (format!("POP {}", STACK[p]), 1),
        0xc2 | 0xca | 0xd2 | 0xda => (format!("JP {},${word:04X}", CC[y]), 3),
        0xc3 => (format!("JP ${word:04X}"), 3),
        0xc4 | 0xcc | 0xd4 | 0xdc => (format!("CALL {},${word:04X}", CC[y]), 3),
        0xc5 | 0xd5 | 0xe5 | 0xf5 => (format!("PUSH {}", STACK[p]), 1),
        0xc6 | 0xce | 0xd6 | 0xde | 0xe6 | 0xee | 0xf6 | 0xfe => (format!("{}${b:02X}", ALU[y]), 2),
        0xc7 | 0xcf | 0xd7 | 0xdf | 0xe7 | 0xef | 0xf7 | 0xff => (format!("RST ${:02X}", y * 8), 1),
        0xc9 => ("RET".into(), 1),
        0xcb => (extended(b), 2),
        0xcd => (format!("CALL ${word:04X}"), 3),
        0xd9 => ("RETI".into(), 1),
        0xe0 => (format!("LDH ($FF{b:02X}),A"), 2),
        0xe2 => ("LDH (C),A".into(), 1),
        0xe8 => (format!("ADD SP,{rel:+}"), 2),
        0xe9 => ("JP HL".into(), 1),
        0xea => (format!("LD (${word:04X}),A"), 3),
        0xf0 => (format!("LDH A,($FF{b:02X})"), 2),
        0xf2 => ("LDH A,(C)".into(), 1),
        0xf3 => ("DI".into(), 1),
        0xf8 => (format!("LD HL,SP{rel:+}"), 2),
        0xf9 => ("LD SP,HL".into(), 1),
        0xfa => (format!("LD A,(${word:04X})"), 3),
        0xfb => ("EI".into(), 1),
        0xd3 | 0xdb | 0xdd | 0xe3 | 0xe4 | 0xeb | 0xec | 0xed | 0xf4 | 0xfc | 0xfd => {
            (format!("LOCK ${op:02X}"), 1)
        }
    };
    (text, pc.wrapping_add(len))
}
