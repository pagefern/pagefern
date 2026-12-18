//! Builds without the `net` feature (WebAssembly): no picture is fetched
//! by URL, whatever hosts are allowed.

pub struct Net {
    hosts: Vec<String>,
}

impl Net {
    pub fn new(hosts: Vec<String>) -> Net {
        Net { hosts }
    }

    pub fn allows(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        self.hosts.iter().any(|h| h.eq_ignore_ascii_case(&host))
    }

    pub fn fetch(&self, _url: &str, _limit: usize) -> Result<Vec<u8>, String> {
        Err("could not be fetched: this build of Pagefern does not fetch pictures by URL".into())
    }
}
