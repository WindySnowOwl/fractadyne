use super::*;

#[test]
fn gpus_takes_all_or_card_numbers() {
    assert_eq!(parse_gpus("all"), Ok(Gpus::All));
    assert_eq!(parse_gpus(" ALL "), Ok(Gpus::All));
    assert_eq!(parse_gpus("1,2"), Ok(Gpus::List(vec![1, 2])));
    // The same card twice: two sessions on one card, the one-card machine's test of the path.
    assert_eq!(parse_gpus("1, 1"), Ok(Gpus::List(vec![1, 1])));
    for bad in ["", "0", "1,", "two", "1;2", "6800"] {
        assert!(parse_gpus(bad).is_err(), "{bad:?}");
    }
}

/// The controller logs beside this process, never into its log: the log's check reads the exit line of the
/// last process that wrote to it, and said NO VERDICT for every complete `--gpus` render.
#[test]
fn the_controller_has_a_log_of_its_own() {
    let dir = |given: &[&str], logs: &Path| {
        let mut ca: Vec<String> = given.iter().map(|s| s.to_string()).collect();
        set_controller_logs(&mut ca, logs);
        let at: Vec<usize> = (0..ca.len()).filter(|&i| ca[i] == "--log-dir").collect();
        assert_eq!(at.len(), 1, "one folder: {ca:?}");
        assert!(ca.starts_with(&["--farm-render".to_string(), "t.toml".to_string()]));
        PathBuf::from(&ca[at[0] + 1])
    };
    let logs = Path::new("cfg").join("logs");
    let want = logs.join("guests").join("farm-render");
    let plain = ["--farm-render", "t.toml"];
    assert_eq!(dir(&plain, &logs), want);
    // A folder given on the command line is this process's: the controller gets one inside it.
    let given = ["--farm-render", "t.toml", "--log-dir", "cfg/logs", "--fps", "30"];
    assert_eq!(dir(&given, &logs), want);
    // Started by the app's window, this process is a guest itself: the controller's is beside it.
    assert_eq!(dir(&plain, &logs.join("guests").join("render-tour")), want);
}

#[test]
fn every_refused_option_says_why() {
    for (f, why) in REFUSED {
        assert!(f.starts_with("--") && !why.is_empty(), "{f}");
    }
}
