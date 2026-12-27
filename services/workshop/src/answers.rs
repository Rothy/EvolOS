//! Reads what a model wrote. Nothing in it is trusted.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

pub const MAX_FILES: usize = 2;
const LONGEST_PATH: usize = 120;
/// Bits, masks and small numbers are no guesses about the device.
const SMALL: u64 = 16;

/// The files of FreeBSD that the answer names.
pub fn files(answer: &str) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    let is_around = |letter: char| !letter.is_ascii_alphanumeric() && !"/._-".contains(letter);
    for word in answer.split(is_around) {
        let word = word.trim_end_matches('.');
        if is_file(word) && !files.iter().any(|known| known == word) {
            files.push(word.into());
        }
    }
    files.truncate(MAX_FILES);
    files
}

/// Only drivers. `sys/contrib` also has code from Linux.
fn is_file(path: &str) -> bool {
    path.len() <= LONGEST_PATH
        && path.starts_with("sys/dev/")
        && (path.ends_with(".c") || path.ends_with(".h"))
        && path
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.'))
}

/// The first block of an answer, or all of it if there is none.
pub fn program(answer: &str) -> &str {
    let mut lines = answer.split_inclusive('\n');
    let mut at = 0;
    let is_fence = |line: &str| line.trim_start().starts_with("```");
    let Some(before) = lines.by_ref().find_map(|line| {
        at += line.len();
        is_fence(line).then_some(at)
    }) else {
        return answer.trim();
    };
    let length = lines
        .take_while(|line| !is_fence(line))
        .map(str::len)
        .sum::<usize>();
    answer[before..before + length].trim()
}

/// Numbers with `0x` in the program that no document knows, each only once.
pub fn guesses(program: &str, documents: &str) -> Vec<String> {
    let code = program
        .lines()
        .map(|line| line.split("//").next().unwrap_or(line));
    let mut guesses: Vec<(u64, String)> = Vec::new();
    for (number, word) in code.flat_map(numbers).filter(|(_, word)| is_hex(word)) {
        let is_new = guesses.iter().all(|(known, _)| *known != number);
        if number > SMALL && !is_mask(number) && is_new {
            guesses.push((number, word.to_string()));
        }
    }
    if !guesses.is_empty() {
        for (number, _) in numbers(documents) {
            guesses.retain(|(guess, _)| *guess != number);
        }
    }
    guesses.into_iter().map(|(_, word)| word).collect()
}

fn is_hex(word: &str) -> bool {
    word.starts_with("0x") || word.starts_with("0X")
}

fn is_mask(number: u64) -> bool {
    number.is_power_of_two() || (number + 1).is_power_of_two()
}

/// All numbers in a text, as they are used in C and in JavaScript.
fn numbers(text: &str) -> impl Iterator<Item = (u64, &str)> {
    let words = text.split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_');
    words.filter_map(|word| {
        let digits = word.trim_end_matches(['u', 'U', 'l', 'L']);
        let number = match digits.get(..2).filter(|_| is_hex(digits)) {
            Some(_) => u64::from_str_radix(&digits[2..], 16),
            None => digits.parse(),
        };
        Some((number.ok().filter(|number| *number < u64::MAX)?, word))
    })
}

/// Why EvolOS may not use a document, by what its license says in a line that
/// machines read.
pub fn refusal(document: &str) -> Option<String> {
    let mut lines = document.lines().take(100);
    let license = lines.find_map(|line| line.split_once("SPDX-License-Identifier:"))?;
    let license = license.1.trim().trim_end_matches("*/").trim();
    let only = ["GPL-2.0", "GPL-2.0-only", "GPL-2.0 WITH Linux-syscall-note"];
    only.contains(&license.trim_matches(['(', ')'])).then(|| {
        format!(
            "The license of this file is {license}. A driver for EvolOS cannot be made from it. \
             Choose a data sheet or code with a free license such as BSD or MIT."
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_come_from_the_drivers_of_freebsd() {
        let answer = "1. `sys/dev/usb/serial/uftdi.c`\n- sys/dev/usb/serial/uftdi_reg.h.\n\
                      sys/dev/usb/serial/uftdi.c, sys/dev/usb/usbdevs.h";
        let expected = [
            "sys/dev/usb/serial/uftdi.c",
            "sys/dev/usb/serial/uftdi_reg.h",
        ];
        assert_eq!(files(answer), expected);
        for bad in [
            "none",
            "",
            "sys/contrib/dev/iwm.c",
            "sys/dev/../contrib/a.c",
            "sys/dev//a.c",
            "sys/dev/.git/a.c",
            "sys/dev/a.c?x=1/a.md",
            "https://example.com/sys/dev/a.py",
            "/sys/dev/a.c",
            &format!("sys/dev/{}.c", "a".repeat(200)),
        ] {
            let files = files(bad);
            assert!(
                files.is_empty() || files == ["sys/dev/a.c"],
                "{bad}: {files:?}"
            );
        }
        assert!(files("sys/contrib/a.c https://a.b/sys/dev/a.c").is_empty());
    }

    #[test]
    fn the_program_is_the_first_block() {
        let answer = "The answer was too short.\n\n```js\nlet a = 1;\nlet b;\n```\nThat is it.\n\
                      ```\nno\n```";
        assert_eq!(program(answer), "let a = 1;\nlet b;");
        assert_eq!(program(" let a = 1;\n"), "let a = 1;");
        assert_eq!(program("```\nlet a = 1;"), "let a = 1;");
        for empty in ["", "```", "```js\n```", "text\n```js"] {
            assert_eq!(program(empty), "", "{empty}");
        }
    }

    #[test]
    fn numbers_without_a_source_are_found() {
        let documents = "#define GET_STATUS 0x65U /* 101 */\n#define SPEED 9600\nid 0x4433";
        let program = "const A = 0x65; // 0x99\nconst B = 0x2580;\nconst C = 0xFF & 0x80 | 0x07;\n\
                       const D = 0x4434; usb.write(0x4434, [0xABcd]);\nconst E = 17;";
        assert_eq!(guesses(program, documents), ["0x4434", "0xABcd"]);
        assert!(guesses("0xffffffffffffffff 0x 0xzz 0xfffffffffffffffffff", "").is_empty());
    }

    #[test]
    fn code_of_linux_is_no_source() {
        for bad in [
            "// SPDX-License-Identifier: GPL-2.0\n",
            "/* SPDX-License-Identifier: GPL-2.0-only */",
            "/* a */\n/* SPDX-License-Identifier: GPL-2.0 WITH Linux-syscall-note */",
        ] {
            assert!(refusal(bad).is_some(), "{bad}");
        }
        for good in [
            "",
            "A data sheet",
            "/*-\n * SPDX-License-Identifier: BSD-2-Clause\n",
            "// SPDX-License-Identifier: GPL-2.0-or-later",
            "// SPDX-License-Identifier: (GPL-2.0 OR BSD-3-Clause)",
        ] {
            assert_eq!(refusal(good), None, "{good}");
        }
    }
}
