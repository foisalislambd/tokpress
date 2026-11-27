//! Local certificate authority and TLS material for transparent mode.
//!
//! The CA private key and the leaf private key are written with mode `0600`
//! and are never logged. The public CA certificate is the only file intended
//! for the trust store.

use std::fs;
use std::path::Path;

use rcgen::{
    date_time_ymd, BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa,
    KeyPair, KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

/// A generated CA and leaf certificate pair.
#[derive(Clone, Debug)]
pub struct TlsMaterial {
    /// PEM-encoded local CA certificate (public).
    pub ca_cert_pem: String,
    /// PEM-encoded local CA private key (secret, never log).
    pub ca_key_pem: String,
    /// PEM-encoded leaf certificate with every intercepted host in its SAN.
    pub leaf_cert_pem: String,
    /// PEM-encoded leaf private key (secret, never log).
    pub leaf_key_pem: String,
}

impl TlsMaterial {
    /// DER bytes of the CA certificate, for building a test client root store.
    pub fn ca_cert_der(&self) -> Result<Vec<u8>, String> {
        pem_cert_to_der(&self.ca_cert_pem)
    }

    /// DER bytes of the leaf certificate.
    pub fn leaf_cert_der(&self) -> Result<Vec<u8>, String> {
        pem_cert_to_der(&self.leaf_cert_pem)
    }

    /// DER bytes of the leaf private key (PKCS#8).
    pub fn leaf_key_der(&self) -> Result<Vec<u8>, String> {
        pem_private_key_to_der(&self.leaf_key_pem)
    }
}

/// Generate a fresh CA and a leaf certificate valid for `hosts`.
///
/// The leaf has a long validity window. The CA is valid for fifteen years, so
/// a re-run of `transparent enable` can be trusted once and used for the
/// lifetime of a developer setup. A fresh CA is generated on every enable; a
/// re-enable therefore replaces the trusted certificate in one step.
pub fn generate_material(hosts: &[String]) -> Result<TlsMaterial, String> {
    if hosts.is_empty() {
        return Err("cannot build a transparent certificate without hosts".to_string());
    }

    let ca_key = KeyPair::generate().map_err(|error| format!("cannot generate CA key: {error}"))?;
    let mut ca_params = CertificateParams::new(Vec::new())
        .map_err(|error| format!("cannot build CA parameters: {error}"))?;
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca_params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    ca_params
        .distinguished_name
        .push(DnType::OrganizationName, "tokpress");
    ca_params
        .distinguished_name
        .push(DnType::CommonName, "tokpress local CA");
    ca_params.not_before = date_time_ymd(2020, 1, 1);
    ca_params.not_after = date_time_ymd(2035, 1, 1);
    let ca_cert = ca_params
        .self_signed(&ca_key)
        .map_err(|error| format!("cannot sign CA certificate: {error}"))?;

    let leaf_key =
        KeyPair::generate().map_err(|error| format!("cannot generate leaf key: {error}"))?;
    let mut leaf_params = CertificateParams::new(hosts.to_vec())
        .map_err(|error| format!("cannot build leaf parameters: {error}"))?;
    leaf_params.is_ca = IsCa::NoCa;
    leaf_params.key_usages = vec![
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::KeyEncipherment,
    ];
    leaf_params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    leaf_params
        .distinguished_name
        .push(DnType::OrganizationName, "tokpress");
    leaf_params
        .distinguished_name
        .push(DnType::CommonName, "tokpress transparent proxy");
    leaf_params.not_before = date_time_ymd(2020, 1, 1);
    leaf_params.not_after = date_time_ymd(2036, 1, 1);
    let leaf_cert = leaf_params
        .signed_by(&leaf_key, &ca_cert, &ca_key)
        .map_err(|error| format!("cannot sign leaf certificate: {error}"))?;

    Ok(TlsMaterial {
        ca_cert_pem: ca_cert.pem(),
        ca_key_pem: ca_key.serialize_pem(),
        leaf_cert_pem: leaf_cert.pem(),
        leaf_key_pem: leaf_key.serialize_pem(),
    })
}

/// File names inside the transparent state directory.
pub const CA_CERT_FILE: &str = "ca-cert.pem";
pub const CA_KEY_FILE: &str = "ca-key.pem";
pub const LEAF_CERT_FILE: &str = "leaf-cert.pem";
pub const LEAF_KEY_FILE: &str = "leaf-key.pem";

/// Write material to `dir`, with private keys readable only by the owner.
pub fn write_material(dir: &Path, material: &TlsMaterial) -> Result<(), String> {
    crate::transparent::create_private_dir(dir)?;
    write_secret(&dir.join(CA_KEY_FILE), material.ca_key_pem.as_bytes())?;
    write_secret(&dir.join(LEAF_KEY_FILE), material.leaf_key_pem.as_bytes())?;
    write_public(&dir.join(CA_CERT_FILE), material.ca_cert_pem.as_bytes())?;
    write_public(&dir.join(LEAF_CERT_FILE), material.leaf_cert_pem.as_bytes())?;
    Ok(())
}

/// Load material previously written by [`write_material`].
pub fn read_material(dir: &Path) -> Result<TlsMaterial, String> {
    Ok(TlsMaterial {
        ca_cert_pem: read_text(&dir.join(CA_CERT_FILE))?,
        ca_key_pem: read_text(&dir.join(CA_KEY_FILE))?,
        leaf_cert_pem: read_text(&dir.join(LEAF_CERT_FILE))?,
        leaf_key_pem: read_text(&dir.join(LEAF_KEY_FILE))?,
    })
}

/// Remove all generated certificate files. Private keys are never logged.
pub fn remove_material(dir: &Path) {
    for name in [CA_CERT_FILE, CA_KEY_FILE, LEAF_CERT_FILE, LEAF_KEY_FILE] {
        let _ = fs::remove_file(dir.join(name));
    }
}

/// Convert a PEM certificate to DER.
pub fn pem_cert_to_der(pem_text: &str) -> Result<Vec<u8>, String> {
    let parsed =
        pem::parse(pem_text).map_err(|error| format!("invalid PEM certificate: {error}"))?;
    if parsed.tag() != "CERTIFICATE" {
        return Err("expected a CERTIFICATE PEM block".to_string());
    }
    Ok(parsed.contents().to_vec())
}

/// Convert a PEM PKCS#8 private key to DER.
pub fn pem_private_key_to_der(pem_text: &str) -> Result<Vec<u8>, String> {
    let parsed = pem::parse(pem_text).map_err(|error| format!("invalid PEM key: {error}"))?;
    if parsed.tag() != "PRIVATE KEY" {
        return Err("expected a PRIVATE KEY PEM block".to_string());
    }
    Ok(parsed.contents().to_vec())
}

/// Build the rustls certificate chain and private key for the leaf.
pub fn leaf_rustls_material(
    material: &TlsMaterial,
) -> Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>), String> {
    let cert = CertificateDer::from(pem_cert_to_der(&material.leaf_cert_pem)?);
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pem_private_key_to_der(
        &material.leaf_key_pem,
    )?));
    Ok((vec![cert], key))
}

fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("cannot read {}: {error}", path.display()))
}

fn write_secret(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_mode(path, bytes, 0o600)
}

fn write_public(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_mode(path, bytes, 0o644)
}

fn write_mode(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(mode);
    }
    #[cfg(not(unix))]
    let _ = mode;
    let mut file = options
        .open(path)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    use std::io::Write;
    file.write_all(bytes)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
            .map_err(|error| format!("cannot protect {}: {error}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_a_ca_and_a_leaf_for_every_host() {
        let material = generate_material(&[
            "api.openai.com".to_string(),
            "api.anthropic.com".to_string(),
        ])
        .unwrap();
        assert!(material.ca_cert_pem.contains("BEGIN CERTIFICATE"));
        assert!(material.ca_key_pem.contains("BEGIN PRIVATE KEY"));
        assert!(material.leaf_cert_pem.contains("BEGIN CERTIFICATE"));
        assert!(material.leaf_key_pem.contains("BEGIN PRIVATE KEY"));
        assert!(!material.ca_cert_pem.contains("PRIVATE"));
        assert!(material.ca_cert_der().unwrap().len() > 100);
        assert!(material.leaf_cert_der().unwrap().len() > 100);
        assert!(material.leaf_key_der().unwrap().len() > 32);
    }

    #[test]
    fn material_round_trips_through_private_files() {
        let dir = std::env::temp_dir().join(format!(
            "tokpress-ca-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let material = generate_material(&["api.openai.com".to_string()]).unwrap();
        write_material(&dir, &material).unwrap();
        let loaded = read_material(&dir).unwrap();
        assert_eq!(loaded.ca_cert_pem, material.ca_cert_pem);
        assert_eq!(loaded.leaf_key_pem, material.leaf_key_pem);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let key_mode = fs::metadata(dir.join(CA_KEY_FILE))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(key_mode, 0o600, "CA key must be private");
            let leaf_mode = fs::metadata(dir.join(LEAF_KEY_FILE))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(leaf_mode, 0o600, "leaf key must be private");
        }
        let (chain, key) = leaf_rustls_material(&loaded).unwrap();
        assert_eq!(chain.len(), 1);
        assert!(matches!(key, PrivateKeyDer::Pkcs8(_)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_empty_host_lists() {
        assert!(generate_material(&[]).is_err());
    }
}
