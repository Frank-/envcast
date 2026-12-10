use std::collections::HashSet;

use crate::secret::ValueShape;

#[derive(Debug, Clone)]
pub struct KeyCandidate { pub key: String, pub shape: ValueShape }

#[derive(Debug, Clone)]
pub struct DriftCandidate { pub from_key: String, pub to_key: String, pub score: f64 }

pub fn detect_drift(unmatched: &[KeyCandidate], added: &[KeyCandidate], threshold: f64) -> Vec<DriftCandidate> {
    if unmatched.is_empty() || added.is_empty() { return Vec::new(); }
    let u_tokens: Vec<Vec<String>> = unmatched.iter().map(|c| tokenize(&c.key)).collect();
    let n_tokens: Vec<Vec<String>> = added.iter().map(|c| tokenize(&c.key)).collect();

    let mut pairs = Vec::new();
    for (ui, u) in unmatched.iter().enumerate() {
        let u_up = u.key.to_ascii_uppercase();
        for (ni, n) in added.iter().enumerate() {
            let n_up = n.key.to_ascii_uppercase();
            let sm = if u.shape == n.shape && !matches!(u.shape, ValueShape::Opaque | ValueShape::Empty) { 1.0 } else { 0.0 };
            let score = (0.55 * weighted_jaccard(&u_tokens[ui], &n_tokens[ni]) + 0.35 * jaro_winkler(&u_up, &n_up) + 0.10 * sm).min(1.0);
            if score >= threshold { pairs.push((ui, ni, score)); }
        }
    }

    pairs.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)).then_with(|| a.1.cmp(&b.1)));
    let (mut used_u, mut used_n, mut chosen) = (vec![false; unmatched.len()], vec![false; added.len()], Vec::new());
    for (ui, ni, score) in pairs {
        if !used_u[ui] && !used_n[ni] {
            used_u[ui] = true;
            used_n[ni] = true;
            chosen.push((ui, DriftCandidate { from_key: unmatched[ui].key.clone(), to_key: added[ni].key.clone(), score }));
        }
    }
    chosen.sort_by_key(|(ui, _)| *ui);
    chosen.into_iter().map(|(_, c)| c).collect()
}

fn tokenize(key: &str) -> Vec<String> {
    key.split('_').filter(|s| !s.is_empty()).map(canonical_token).collect()
}

fn canonical_token(tok: &str) -> String {
    let up = tok.to_ascii_uppercase();
    match up.as_str() {
        "DB" | "DATABASE" => "DATABASE",
        "PWD" | "PASS" | "PASSWORD" => "PASSWORD",
        "URI" | "URL" => "URL",
        "HOST" | "HOSTNAME" => "HOSTNAME",
        "ADDR" | "ADDRESS" => "ADDRESS",
        "SEC" | "SECRET" => "SECRET",
        "KEY" | "TOKEN" => "TOKEN",
        "ENV" | "ENVIRONMENT" => "ENVIRONMENT",
        "APP" | "SERVICE" => "SERVICE",
        "MSG" | "MESSAGE" => "MESSAGE",
        "CFG" | "CONF" | "CONFIG" => "CONFIG",
        "MAX" | "LIMIT" => "LIMIT",
        _ => return up,
    }.to_string()
}

fn weighted_jaccard(u_tokens: &[String], n_tokens: &[String]) -> f64 {
    let set_u: HashSet<&str> = u_tokens.iter().map(String::as_str).collect();
    let set_n: HashSet<&str> = n_tokens.iter().map(String::as_str).collect();
    let union_len = set_u.union(&set_n).count();
    if union_len == 0 { return 0.0; }
    let base = set_u.intersection(&set_n).count() as f64 / union_len as f64;
    let boost = (!u_tokens.is_empty() && u_tokens.first() == n_tokens.first()) || (!u_tokens.is_empty() && u_tokens.last() == n_tokens.last());
    if boost { (base * 1.25).min(1.0) } else { base }
}

fn jaro_winkler(a: &str, b: &str) -> f64 {
    if a == b { return 1.0; }
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    if ab.is_empty() || bb.is_empty() { return 0.0; }
    let dist = (ab.len().max(bb.len()) / 2).saturating_sub(1);
    let (mut am, mut bm, mut matches) = (vec![false; ab.len()], vec![false; bb.len()], 0usize);
    for (i, &ca) in ab.iter().enumerate() {
        for j in i.saturating_sub(dist)..(i + dist + 1).min(bb.len()) {
            if !bm[j] && ca == bb[j] { am[i] = true; bm[j] = true; matches += 1; break; }
        }
    }
    if matches == 0 { return 0.0; }
    let (mut trans, mut k) = (0usize, 0usize);
    for (i, &matched) in am.iter().enumerate() {
        if !matched { continue; }
        while !bm[k] { k += 1; }
        if ab[i] != bb[k] { trans += 1; }
        k += 1;
    }
    let m = matches as f64;
    let jaro = (m / ab.len() as f64 + m / bb.len() as f64 + (m - trans as f64 / 2.0) / m) / 3.0;
    let prefix = ab.iter().zip(bb.iter()).take(4).take_while(|(x, y)| x == y).count() as f64;
    jaro + prefix * 0.1 * (1.0 - jaro)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jaro_winkler_handles_identical_empty_disjoint_and_prefix() {
        assert_eq!(jaro_winkler("DATABASE_URL", "DATABASE_URL"), 1.0);
        assert_eq!(jaro_winkler("", "ABC"), 0.0);
        assert_eq!(jaro_winkler("ABC", "XYZ"), 0.0);
        assert!(jaro_winkler("DATABASE_URL", "DATABASE_URI") > 0.9);
    }

    #[test]
    fn weighted_jaccard_applies_boundary_boost() {
        let a = tokenize("REDIS_URL");
        let b = tokenize("REDIS_HOST");
        assert_eq!(weighted_jaccard(&a, &a), 1.0);
        assert_eq!(weighted_jaccard(&a, &tokenize("SMTP_PORT")), 0.0);
        // base = 1/3, boosted by 1.25 -> > 0.41
        assert!(weighted_jaccard(&a, &b) > 0.41);
    }

    #[test]
    fn canonical_token_normalizes_synonyms() {
        assert_eq!(tokenize("DB_PWD"), vec!["DATABASE", "PASSWORD"]);
        assert_eq!(tokenize("DATABASE_PASS"), vec!["DATABASE", "PASSWORD"]);
        assert_eq!(tokenize("API_SEC_KEY"), vec!["API", "SECRET", "TOKEN"]);
        assert_eq!(tokenize("REDIS_URI"), vec!["REDIS", "URL"]);
        assert_eq!(tokenize("APP_CFG_MAX"), vec!["SERVICE", "CONFIG", "LIMIT"]);
    }

    #[test]
    fn detect_drift_applies_shape_bonus_and_greedy_matching() {
        let same_shape = detect_drift(
            &[KeyCandidate { key: "PRIMARY_ENDPOINT".into(), shape: ValueShape::Url }],
            &[KeyCandidate { key: "SERVICE_ENDPOINT".into(), shape: ValueShape::Url }],
            0.0,
        );
        let diff_shape = detect_drift(
            &[KeyCandidate { key: "PRIMARY_ENDPOINT".into(), shape: ValueShape::Url }],
            &[KeyCandidate { key: "SERVICE_ENDPOINT".into(), shape: ValueShape::Integer }],
            0.0,
        );
        let opaque_shape = detect_drift(
            &[KeyCandidate { key: "PRIMARY_ENDPOINT".into(), shape: ValueShape::Opaque }],
            &[KeyCandidate { key: "SERVICE_ENDPOINT".into(), shape: ValueShape::Opaque }],
            0.0,
        );
        assert!((same_shape[0].score - diff_shape[0].score - 0.10).abs() < 1e-9);
        assert!((same_shape[0].score - opaque_shape[0].score - 0.10).abs() < 1e-9);
    }
}
