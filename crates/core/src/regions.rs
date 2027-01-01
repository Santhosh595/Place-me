//! Curated home regions: one country choice on first run drives the
//! timezone default, the Home/Remote/Elsewhere location buckets, and
//! which public sources quick-start creates.
//!
//! # Why a table, not per-country code
//!
//! The brief's first version of this problem hardcoded India in three
//! places (the bucket rule, the quick-start set, the timezone default),
//! and each place drifted independently. A region is data, not logic:
//! adding or correcting a country is editing one row here, and every
//! consumer (bucket rule, SQL predicate, quick-start, the frontend
//! picker served by `GET /regions`) reads the same row.
//!
//! # Honesty rules for this table
//!
//! - `pack_kinds` may only name connectors that exist
//!   (`crates/connectors/src/lib.rs::CONNECTOR_IDS`); a test enforces it.
//!   A region whose student sites have no usable public feed gets the
//!   global core plus whatever generic RSS feeds are known-good — never
//!   an invented scraper.
//! - `pack_feeds` URLs are ordinary `rss` sources. The India pack keeps
//!   the seven feeds that were each fetched and confirmed non-empty
//!   (see the old `PUBLIC_FEEDS` note in `routes_sources.rs`); other
//!   regions reuse that same verified set, subsetted. Adding a new feed
//!   URL here means fetching it first and recording that it answered.
//! - `markers` are whole-token city names, curated per region the way
//!   `INDIA_MARKERS` was: capitals and major tech/student hubs. They are
//!   only ever matched against the *chosen* home region, so a collision
//!   across regions (Cambridge UK/US) cannot misfile a listing.
//!
//! The India pack reproduces the pre-regions quick-start — same 15
//! kinds, and the feeds each verified non-empty (LaraJobs dropped
//! 2026-12-25 when its feed began returning 404) — so an install that
//! never picks a country behaves as it did before. A test asserts it.

use serde::Serialize;

/// One selectable home country.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Region {
    /// ISO 3166-1 alpha-2, uppercase ("IN", "DE").
    pub code: &'static str,
    /// Display name ("India", "Germany").
    pub label: &'static str,
    /// Default IANA timezone when the reader picks this region and does
    /// not supply their own.
    pub timezone: &'static str,
    /// BCP-47 locale for number/date/currency formatting ("en-IN").
    pub locale: &'static str,
    /// ISO 4217 currency code, used to format stipends in the reader's
    /// own currency where the frontend shows one.
    pub currency: &'static str,
    /// Whole-token home markers (cities). See the module docs.
    pub markers: &'static [&'static str],
    /// Connector kind ids quick-start creates/enables for this region,
    /// in creation order.
    pub pack_kinds: &'static [&'static str],
    /// `(name, url)` RSS presets quick-start creates for this region.
    pub pack_feeds: &'static [(&'static str, &'static str)],
}

/// What `GET /regions` serves: identity + defaults, never the markers
/// or packs (the pack is a server-side setup choice, not UI state).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionSummary {
    pub code: &'static str,
    pub label: &'static str,
    pub timezone: &'static str,
    pub locale: &'static str,
    pub currency: &'static str,
}

impl Region {
    /// Case-insensitive exact lookup by ISO code.
    pub fn by_code(raw: &str) -> Option<&'static Region> {
        let code = raw.trim().to_ascii_uppercase();
        REGIONS.iter().find(|r| r.code == code)
    }

    /// Every selectable region, in picker order.
    pub fn all() -> &'static [Region] {
        REGIONS
    }

    /// The legacy India region: what an install with no chosen country
    /// (profile `home_country` NULL) has always behaved as.
    pub fn legacy() -> &'static Region {
        Region::by_code("IN").expect("IN is a curated region")
    }

    pub fn summary(self) -> RegionSummary {
        RegionSummary {
            code: self.code,
            label: self.label,
            timezone: self.timezone,
            locale: self.locale,
            currency: self.currency,
        }
    }
}

// ---------------------------------------------------------------------
// Packs. The global core is what every region gets; regional flavour
// is only a choice among existing connectors/feeds. Kind order within
// a pack is the order sources are created in, which is also roughly
// the order the Sources page lists them.
// ---------------------------------------------------------------------

/// Remote boards + hackathon/activity feeds that need no key and are
/// useful to a student anywhere.
const GLOBAL_CORE_KINDS: &[&str] = &[
    "simplifyjobs",
    "devpost",
    "mlh",
    "ctftime",
    "remotive",
    "arbeitnow",
    "remoteok",
    "jobicy",
    "himalayas",
    "workingnomads",
    "studentperks",
    "resourify",
];

/// The seven public RSS feeds each fetched and confirmed non-empty on
/// 2026-10-27 (see the old `PUBLIC_FEEDS` note in `routes_sources.rs`).
const FEED_WE_WORK_REMOTELY: (&str, &str) = (
    "We Work Remotely",
    "https://weworkremotely.com/remote-jobs.rss",
);
const FEED_EU_REMOTE_JOBS: (&str, &str) = ("EU Remote Jobs", "https://euremotejobs.com/feed/");
const FEED_NODESK: (&str, &str) = (
    "NoDesk Remote Jobs",
    "https://nodesk.co/remote-jobs/index.xml",
);
const FEED_JOBSPRESSO: (&str, &str) = ("Jobspresso", "https://jobspresso.co/jobs/feed/");
const FEED_PYTHON_JOBS: (&str, &str) =
    ("Python Job Board", "https://www.python.org/jobs/feed/rss/");
// LaraJobs removed 2026-12-25: `https://larajobs.com/feed` (and its `/rss`
// successor) return 404 since the board rebuild.
const FEED_VUEJOBS: (&str, &str) = ("VueJobs", "https://vuejobs.com/feed");
const FEED_WORDPRESS_JOBS: (&str, &str) = ("WordPress Jobs", "https://jobs.wordpress.net/feed/");

/// The pre-regions quick-start feed set, verbatim.
const LEGACY_FEEDS: &[(&str, &str)] = &[
    FEED_WE_WORK_REMOTELY,
    FEED_EU_REMOTE_JOBS,
    FEED_NODESK,
    FEED_JOBSPRESSO,
    FEED_PYTHON_JOBS,
    FEED_VUEJOBS,
    FEED_WORDPRESS_JOBS,
];

/// Generic remote feed subset for regions without an EU flavour.
const REMOTE_FEEDS: &[(&str, &str)] = &[
    FEED_WE_WORK_REMOTELY,
    FEED_NODESK,
    FEED_JOBSPRESSO,
    FEED_PYTHON_JOBS,
];

/// European remote feed subset.
const EU_FEEDS: &[(&str, &str)] = &[FEED_WE_WORK_REMOTELY, FEED_EU_REMOTE_JOBS, FEED_NODESK];

/// The pre-regions quick-start kind set, verbatim, for India.
const IN_KINDS: &[&str] = &[
    "internshala",
    "simplifyjobs",
    "unstop",
    "devfolio",
    "devpost",
    "mlh",
    "ctftime",
    "remotive",
    "arbeitnow",
    "remoteok",
    "jobicy",
    "himalayas",
    "workingnomads",
    "studentperks",
    "resourify",
];

const EU_KINDS: &[&str] = &[
    "simplifyjobs",
    "devpost",
    "mlh",
    "ctftime",
    "remotive",
    "arbeitnow",
    "remoteok",
    "jobicy",
    "himalayas",
    "workingnomads",
    "studentperks",
    "resourify",
];

const CORE_KINDS: &[&str] = GLOBAL_CORE_KINDS;

/// The region table, in picker order (roughly descending student/dev
/// population). India first: it is the legacy default and the author's
/// home install.
pub const REGIONS: &[Region] = &[
    Region {
        code: "IN",
        label: "India",
        timezone: "Asia/Kolkata",
        locale: "en-IN",
        currency: "INR",
        markers: &[
            "bangalore",
            "bengaluru",
            "bangaluru",
            "delhi",
            "mumbai",
            "hyderabad",
            "chennai",
            "kolkata",
            "pune",
            "gurgaon",
            "gurugram",
            "noida",
            "ahmedabad",
            "indore",
            "jaipur",
            "kochi",
            "coimbatore",
            "cochin",
            "trichy",
            "thiruvananthapuram",
            "mysore",
            "mysuru",
            "patna",
            "kanpur",
            "nagpur",
            "vadodara",
            "lucknow",
            "bhopal",
            "guwahati",
            "chandigarh",
            "dehradun",
            "madurai",
            "ghaziabad",
            "thane",
            "navi mumbai",
            "surat",
            "varanasi",
            "jamshedpur",
            "agra",
            "amritsar",
            "allahabad",
            "ranchi",
            "bhubaneswar",
            "cuttack",
            "kozhikode",
            "thrissur",
            "mangaluru",
            "hubballi",
            "jodhpur",
            "udaipur",
            "jabalpur",
            "gwalior",
            "tirupati",
            "warangal",
            "ramagundam",
            "visakhapatnam",
            "bhavnagar",
            "bhilai",
            "durgapur",
            "asansol",
            "siliguri",
            "ims",
            "shillong",
        ],
        pack_kinds: IN_KINDS,
        pack_feeds: LEGACY_FEEDS,
    },
    Region {
        code: "US",
        label: "United States",
        timezone: "America/New_York",
        locale: "en-US",
        currency: "USD",
        markers: &[
            "new york",
            "san francisco",
            "seattle",
            "austin",
            "boston",
            "chicago",
            "los angeles",
            "san jose",
            "mountain view",
            "palo alto",
            "sunnyvale",
            "denver",
            "atlanta",
            "washington dc",
            "pittsburgh",
            "cambridge ma",
            "raleigh",
            "durham",
            "san diego",
            "portland",
            "phoenix",
            "dallas",
            "houston",
            "miami",
            "nashville",
        ],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "GB",
        label: "United Kingdom",
        timezone: "Europe/London",
        locale: "en-GB",
        currency: "GBP",
        markers: &[
            "london",
            "manchester",
            "birmingham",
            "leeds",
            "glasgow",
            "edinburgh",
            "bristol",
            "liverpool",
            "sheffield",
            "newcastle",
            "cardiff",
            "belfast",
            "oxford",
            "cambridge",
            "southampton",
        ],
        pack_kinds: EU_KINDS,
        pack_feeds: EU_FEEDS,
    },
    Region {
        code: "CA",
        label: "Canada",
        timezone: "America/Toronto",
        locale: "en-CA",
        currency: "CAD",
        markers: &[
            "toronto",
            "vancouver",
            "montreal",
            "ottawa",
            "calgary",
            "edmonton",
            "waterloo",
            "quebec city",
            "winnipeg",
            "halifax",
            "victoria",
        ],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "DE",
        label: "Germany",
        timezone: "Europe/Berlin",
        locale: "de-DE",
        currency: "EUR",
        markers: &[
            "berlin",
            "munich",
            "hamburg",
            "cologne",
            "frankfurt",
            "stuttgart",
            "dusseldorf",
            "dortmund",
            "essen",
            "leipzig",
            "dresden",
            "hanover",
            "nuremberg",
            "freiburg",
            "aachen",
            "karlsruhe",
        ],
        pack_kinds: EU_KINDS,
        pack_feeds: EU_FEEDS,
    },
    Region {
        code: "FR",
        label: "France",
        timezone: "Europe/Paris",
        locale: "fr-FR",
        currency: "EUR",
        markers: &[
            "paris",
            "lyon",
            "marseille",
            "toulouse",
            "bordeaux",
            "nantes",
            "lille",
            "strasbourg",
            "montpellier",
            "grenoble",
            "rennes",
        ],
        pack_kinds: EU_KINDS,
        pack_feeds: EU_FEEDS,
    },
    Region {
        code: "NL",
        label: "Netherlands",
        timezone: "Europe/Amsterdam",
        locale: "nl-NL",
        currency: "EUR",
        markers: &[
            "amsterdam",
            "rotterdam",
            "utrecht",
            "eindhoven",
            "the hague",
            "groningen",
            "maastricht",
            "delft",
        ],
        pack_kinds: EU_KINDS,
        pack_feeds: EU_FEEDS,
    },
    Region {
        code: "ES",
        label: "Spain",
        timezone: "Europe/Madrid",
        locale: "es-ES",
        currency: "EUR",
        markers: &[
            "madrid",
            "barcelona",
            "valencia",
            "seville",
            "bilbao",
            "malaga",
            "zaragoza",
            "alicante",
            "granada",
        ],
        pack_kinds: EU_KINDS,
        pack_feeds: EU_FEEDS,
    },
    Region {
        code: "IT",
        label: "Italy",
        timezone: "Europe/Rome",
        locale: "it-IT",
        currency: "EUR",
        markers: &[
            "milan", "rome", "turin", "naples", "bologna", "florence", "genoa", "venice",
        ],
        pack_kinds: EU_KINDS,
        pack_feeds: EU_FEEDS,
    },
    Region {
        code: "PL",
        label: "Poland",
        timezone: "Europe/Warsaw",
        locale: "pl-PL",
        currency: "PLN",
        markers: &[
            "warsaw", "krakow", "gdansk", "wroclaw", "poznan", "lodz", "katowice",
        ],
        pack_kinds: EU_KINDS,
        pack_feeds: EU_FEEDS,
    },
    Region {
        code: "BR",
        label: "Brazil",
        timezone: "America/Sao_Paulo",
        locale: "pt-BR",
        currency: "BRL",
        markers: &[
            "sao paulo",
            "rio de janeiro",
            "belo horizonte",
            "curitiba",
            "porto alegre",
            "salvador",
            "fortaleza",
            "florianopolis",
        ],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "MX",
        label: "Mexico",
        timezone: "America/Mexico_City",
        locale: "es-MX",
        currency: "MXN",
        markers: &[
            "mexico city",
            "guadalajara",
            "monterrey",
            "puebla",
            "tijuana",
            "merida",
        ],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "PK",
        label: "Pakistan",
        timezone: "Asia/Karachi",
        locale: "en-PK",
        currency: "PKR",
        markers: &[
            "karachi",
            "lahore",
            "islamabad",
            "rawalpindi",
            "faisalabad",
            "multan",
        ],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "BD",
        label: "Bangladesh",
        timezone: "Asia/Dhaka",
        locale: "en-BD",
        currency: "BDT",
        markers: &["dhaka", "chattogram", "khulna", "sylhet", "rajshahi"],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "ID",
        label: "Indonesia",
        timezone: "Asia/Jakarta",
        locale: "id-ID",
        currency: "IDR",
        markers: &[
            "jakarta",
            "surabaya",
            "bandung",
            "medan",
            "semarang",
            "yogyakarta",
            "denpasar",
        ],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "PH",
        label: "Philippines",
        timezone: "Asia/Manila",
        locale: "en-PH",
        currency: "PHP",
        markers: &["manila", "quezon city", "cebu", "davao", "makati", "pasig"],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "VN",
        label: "Vietnam",
        timezone: "Asia/Ho_Chi_Minh",
        locale: "vi-VN",
        currency: "VND",
        markers: &["ho chi minh city", "hanoi", "da nang", "can tho"],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "SG",
        label: "Singapore",
        timezone: "Asia/Singapore",
        locale: "en-SG",
        currency: "SGD",
        markers: &["singapore"],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "JP",
        label: "Japan",
        timezone: "Asia/Tokyo",
        locale: "ja-JP",
        currency: "JPY",
        markers: &[
            "tokyo", "osaka", "kyoto", "nagoya", "fukuoka", "sapporo", "yokohama", "kobe",
        ],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "KR",
        label: "South Korea",
        timezone: "Asia/Seoul",
        locale: "ko-KR",
        currency: "KRW",
        markers: &["seoul", "busan", "incheon", "daegu", "daejeon"],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "AU",
        label: "Australia",
        timezone: "Australia/Sydney",
        locale: "en-AU",
        currency: "AUD",
        markers: &[
            "sydney",
            "melbourne",
            "brisbane",
            "perth",
            "adelaide",
            "canberra",
            "hobart",
        ],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "NZ",
        label: "New Zealand",
        timezone: "Pacific/Auckland",
        locale: "en-NZ",
        currency: "NZD",
        markers: &[
            "auckland",
            "wellington",
            "christchurch",
            "hamilton",
            "dunedin",
        ],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "NG",
        label: "Nigeria",
        timezone: "Africa/Lagos",
        locale: "en-NG",
        currency: "NGN",
        markers: &["lagos", "abuja", "port harcourt", "ibadan", "benin city"],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "KE",
        label: "Kenya",
        timezone: "Africa/Nairobi",
        locale: "en-KE",
        currency: "KES",
        markers: &["nairobi", "mombasa", "kisumu"],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "EG",
        label: "Egypt",
        timezone: "Africa/Cairo",
        locale: "ar-EG",
        currency: "EGP",
        markers: &["cairo", "alexandria", "giza", "mansoura"],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
    Region {
        code: "AE",
        label: "United Arab Emirates",
        timezone: "Asia/Dubai",
        locale: "ar-AE",
        currency: "AED",
        markers: &["dubai", "abu dhabi", "sharjah"],
        pack_kinds: CORE_KINDS,
        pack_feeds: REMOTE_FEEDS,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_and_two_letter_uppercase() {
        let mut codes: Vec<&str> = REGIONS.iter().map(|r| r.code).collect();
        codes.sort_unstable();
        let before = codes.len();
        codes.dedup();
        assert_eq!(codes.len(), before, "duplicate region code");
        for r in REGIONS {
            assert_eq!(r.code.len(), 2, "{} is not alpha-2", r.code);
            assert!(r.code.chars().all(|c| c.is_ascii_uppercase()), "{}", r.code);
        }
    }

    #[test]
    fn every_timezone_is_a_real_iana_zone() {
        for r in REGIONS {
            r.timezone
                .parse::<chrono_tz::Tz>()
                .unwrap_or_else(|_| panic!("{}: {} is not an IANA zone", r.code, r.timezone));
        }
    }

    #[test]
    fn by_code_is_case_insensitive_and_trims() {
        assert_eq!(Region::by_code("de").map(|r| r.code), Some("DE"));
        assert_eq!(Region::by_code("  DE  ").map(|r| r.code), Some("DE"));
        assert_eq!(Region::by_code("XX"), None);
        assert_eq!(Region::by_code(""), None);
        assert_eq!(Region::by_code("DEU"), None);
    }

    #[test]
    fn every_pack_kind_is_a_real_connector() {
        // `CONNECTOR_IDS` lives in the connectors crate, which depends on
        // core — so core cannot reference it. The list is duplicated here
        // deliberately; the connectors crate carries the same ids, and
        // `routes_sources::kinds()` (the API surface) is the third copy.
        // A kind in a pack that none of those know would fail loudly at
        // quick-start time, which is why this test exists.
        const KNOWN: &[&str] = &[
            "github",
            "leetcode",
            "ctftime",
            "rss",
            "ats",
            "simplifyjobs",
            "unstop",
            "devfolio",
            "devpost",
            "mlh",
            "internshala",
            "remotive",
            "arbeitnow",
            "remoteok",
            "jobicy",
            "himalayas",
            "workingnomads",
            "studentperks",
            "resourify",
        ];
        for r in REGIONS {
            for kind in r.pack_kinds {
                assert!(
                    KNOWN.contains(kind),
                    "{}: pack names unknown connector {kind}",
                    r.code
                );
            }
        }
    }

    #[test]
    fn every_region_has_markers_and_a_pack() {
        for r in REGIONS {
            assert!(!r.markers.is_empty(), "{} has no markers", r.code);
            assert!(!r.pack_kinds.is_empty(), "{} has no pack", r.code);
            assert!(!r.pack_feeds.is_empty(), "{} has no feeds", r.code);
        }
    }

    #[test]
    fn india_pack_is_the_legacy_quick_start_verbatim() {
        // The pre-regions `QUICK_START_KINDS` / `PUBLIC_FEEDS` from
        // `routes_sources.rs`, copied here so a reorder or a dropped
        // feed is a failing test rather than a silent behaviour change
        // for installs that never pick a country.
        const LEGACY_KINDS: &[&str] = &[
            "internshala",
            "simplifyjobs",
            "unstop",
            "devfolio",
            "devpost",
            "mlh",
            "ctftime",
            "remotive",
            "arbeitnow",
            "remoteok",
            "jobicy",
            "himalayas",
            "workingnomads",
            "studentperks",
            "resourify",
        ];
        const LEGACY_FEEDS: &[(&str, &str)] = &[
            (
                "We Work Remotely",
                "https://weworkremotely.com/remote-jobs.rss",
            ),
            ("EU Remote Jobs", "https://euremotejobs.com/feed/"),
            (
                "NoDesk Remote Jobs",
                "https://nodesk.co/remote-jobs/index.xml",
            ),
            ("Jobspresso", "https://jobspresso.co/jobs/feed/"),
            ("Python Job Board", "https://www.python.org/jobs/feed/rss/"),
            ("VueJobs", "https://vuejobs.com/feed"),
            ("WordPress Jobs", "https://jobs.wordpress.net/feed/"),
        ];
        let india = Region::legacy();
        assert_eq!(india.pack_kinds, LEGACY_KINDS);
        assert_eq!(india.pack_feeds, LEGACY_FEEDS);
    }

    #[test]
    fn non_india_packs_exclude_india_only_kinds() {
        for r in REGIONS.iter().filter(|r| r.code != "IN") {
            for kind in ["internshala", "unstop", "devfolio"] {
                assert!(
                    !r.pack_kinds.contains(&kind),
                    "{} pack unexpectedly includes {kind}",
                    r.code
                );
            }
        }
    }

    #[test]
    fn summary_drops_markers_and_packs() {
        let s = Region::by_code("DE").expect("DE").summary();
        assert_eq!(s.code, "DE");
        assert_eq!(s.timezone, "Europe/Berlin");
        assert_eq!(s.locale, "de-DE");
        assert_eq!(s.currency, "EUR");
    }
}
