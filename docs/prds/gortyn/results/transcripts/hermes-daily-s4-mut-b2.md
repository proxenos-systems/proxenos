# cargo-mutants gate — mut-b2 (2026-10-04)

| repo | verdict | caught | missed | unviable | timeout | seconds |
|---|---|---|---|---|---|---|
| toon-format/toon-rust | instrument_error (mutant_timeout) | 615 | 952 | 353 | 18 | 8177 |
| staktrace/mailparse | instrument_error (mutant_timeout) | 508 | 139 | 49 | 21 | 2484 |
| BurntSushi/xsv | instrument_error (mutant_timeout) | 281 | 85 | 328 | 11 | 2253 |
| aldanor/fast-float-rust | instrument_error (mutant_timeout) | 533 | 136 | 10 | 19 | 2199 |
| vxfemboy/purrcrypt | instrument_error (mutant_timeout) | 311 | 65 | 10 | 17 | 1916 |
| nikolassv/bartib | instrument_error (mutant_timeout) | 112 | 156 | 35 | 7 | 889 |
| chmln/sd | instrument_error (mutant_timeout) | 87 | 33 | 9 | 2 | 313 |

All runs ended with verdict kind `instrument_error` / reason `mutant_timeout` (some mutants hit cargo-mutants' auto-set test timeout); per the goal file the counts are valid and were taken from the MISSED lines in stdout.

## missed_sample

### toon-format/toon-rust
- src/cli/main.rs:129:5: replace parse_indent -> Result<usize, String> with Ok(0)
- src/cli/main.rs:129:5: replace parse_indent -> Result<usize, String> with Ok(1)
- src/cli/main.rs:134:5: replace parse_delimiter -> Result<Delimiter, String> with Ok(Default::default())
- src/cli/main.rs:135:9: delete match arm "comma" | "," in parse_delimiter
- src/cli/main.rs:136:9: delete match arm "tab" | "\t" in parse_delimiter
- src/cli/main.rs:137:9: delete match arm "pipe" | "|" in parse_delimiter
- src/cli/main.rs:145:5: replace get_input -> Result<String> with Ok(String::new())
- src/cli/main.rs:145:5: replace get_input -> Result<String> with Ok("xyzzy".into())
- src/cli/main.rs:147:27: replace match guard path_str != "-" with true in get_input
- src/cli/main.rs:147:27: replace match guard path_str != "-" with false in get_input

### staktrace/mailparse
- src/lib.rs:47:9: replace <impl fmt::Display for MailParseError>::fmt -> fmt::Result with Ok(Default::default())
- src/lib.rs:60:9: replace <impl error::Error for MailParseError>::cause -> Option<&dyn error::Error> with None
- src/lib.rs:61:13: delete match arm MailParseError::QuotedPrintableDecodeError(ref err) in <impl error::Error for MailParseError>::cause
- src/lib.rs:62:13: delete match arm MailParseError::Base64DecodeError(ref err) in <impl error::Error for MailParseError>::cause
- src/lib.rs:68:9: replace <impl error::Error for MailParseError>::source -> Option<&(dyn error::Error +'static)> with None
- src/lib.rs:69:13: delete match arm MailParseError::QuotedPrintableDecodeError(ref err) in <impl error::Error for MailParseError>::source
- src/lib.rs:70:13: delete match arm MailParseError::Base64DecodeError(ref err) in <impl error::Error for MailParseError>::source
- src/lib.rs:107:9: replace <impl fmt::Debug for MailHeader<'a>>::fmt -> fmt::Result with Ok(Default::default())
- src/lib.rs:251:9: replace MailHeader<'a>::get_value_utf8 -> Result<String, MailParseError> with Ok(String::new())
- src/lib.rs:251:9: replace MailHeader<'a>::get_value_utf8 -> Result<String, MailParseError> with Ok("xyzzy".into())

### BurntSushi/xsv
- src/main.rs:124:28: replace match guard err.kind() == io::ErrorKind::BrokenPipe with false in main
- src/main.rs:215:9: replace <impl fmt::Display for CliError>::fmt -> fmt::Result with Ok(Default::default())
- src/main.rs:232:12: delete ! in <impl From<csv::Error> for CliError>::from
- src/main.rs:236:13: delete match arm csv::ErrorKind::Io(v) in <impl From<csv::Error> for CliError>::from
- src/config.rs:114:19: delete ! in Config::no_headers
- src/config.rs:170:9: replace Config::is_std -> bool with false
- src/config.rs:309:33: replace * with + in Config::from_writer
- src/select.rs:68:9: replace <impl fmt::Debug for SelectColumns>::fmt -> fmt::Result with Ok(Default::default())
- src/select.rs:222:21: replace < with <= in SelectorParser::bump
- src/select.rs:287:26: replace || with && in OneSelector::index

### aldanor/fast-float-rust
- src/lib.rs:64:9: replace <impl Display for Error>::fmt -> fmt::Result with Ok(Default::default())
- src/lib.rs:71:9: replace <impl std::error::Error for Error>::description -> &str with ""
- src/lib.rs:71:9: replace <impl std::error::Error for Error>::description -> &str with "xyzzy"
- src/binary.rs:9:48: delete - in compute_float
- src/binary.rs:11:20: replace < with == in compute_float
- src/binary.rs:11:20: replace < with <= in compute_float
- src/binary.rs:19:11: replace == with != in compute_float
- src/binary.rs:20:47: replace && with || in compute_float
- src/binary.rs:20:39: replace >= with < in compute_float
- src/binary.rs:20:42: delete - in compute_float

### vxfemboy/purrcrypt
- src/main.rs:39:5: replace print_usage with ()
- src/main.rs:90:53: replace || with && in parse_args_from_vec
- src/main.rs:90:45: replace == with != in parse_args_from_vec
- src/main.rs:90:60: replace == with != in parse_args_from_vec
- src/main.rs:140:27: replace += with *= in parse_args_from_vec
- src/main.rs:157:27: replace += with *= in parse_args_from_vec
- src/main.rs:186:27: replace += with *= in parse_args_from_vec
- src/main.rs:195:27: replace += with *= in parse_args_from_vec
- src/main.rs:221:5: replace run -> Result<(), Box<dyn std::error::Error>> with Ok(())
- src/main.rs:255:17: delete match arm "cat" in run

### nikolassv/bartib
- src/main.rs:15:5: replace main -> Result<()> with Ok(())
- src/main.rs:295:5: replace run_subcommand -> Result<()> with Ok(())
- src/main.rs:296:9: delete match arm ("start", Some(sub_m)) in run_subcommand
- src/main.rs:309:9: delete match arm ("change", Some(sub_m)) in run_subcommand
- src/main.rs:322:9: delete match arm ("continue", Some(sub_m)) in run_subcommand
- src/main.rs:338:9: delete match arm ("stop", Some(sub_m)) in run_subcommand
- src/main.rs:344:9: delete match arm ("cancel", Some(_)) in run_subcommand
- src/main.rs:345:9: delete match arm ("current", Some(_)) in run_subcommand
- src/main.rs:346:9: delete match arm ("list", Some(sub_m)) in run_subcommand
- src/main.rs:352:9: delete match arm ("report", Some(sub_m)) in run_subcommand

### chmln/sd
- sd/src/lib.rs:49:41: replace > with < in process_sources
- sd/src/lib.rs:92:41: replace > with < in process_sources_line_by_line
- sd/src/lib.rs:171:18: replace < with <= in process_reader_line_by_line
- sd/src/error.rs:24:9: replace <impl fmt::Debug for Error>::fmt -> fmt::Result with Ok(Default::default())
- sd/src/error.rs:34:9: replace <impl fmt::Display for FailedJobs>::fmt -> fmt::Result with Ok(Default::default())
- sd/src/error.rs:45:9: replace <impl fmt::Debug for FailedJobs>::fmt -> fmt::Result with Ok(Default::default())
- sd/src/input.rs:17:9: replace Source::from_paths -> Result<Vec<Self>> with Ok(vec![])
- sd/src/input.rs:30:9: replace Source::from_stdin -> Vec<Self> with vec![]
- sd/src/input.rs:34:9: replace Source::display -> String with String::new()
- sd/src/input.rs:34:9: replace Source::display -> String with "xyzzy".into()
