//! Certificat HTTPS : auto-signé (généré au premier lancement) ou fourni par l'utilisateur.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::CertificateDer;
use sha2::{Digest, Sha256};

/// Certificat et clé prêts à l'emploi.
pub struct MaterielTls {
    pub cert_pem: Vec<u8>,
    pub cle_pem: Vec<u8>,
    /// Empreinte SHA-256 du certificat (hexadécimal minuscule, sans séparateurs).
    pub empreinte: String,
    /// Vrai si le certificat a été généré par Scantock.
    pub auto_signe: bool,
}

/// Calcule l'empreinte SHA-256 du premier certificat d'un fichier PEM.
pub fn empreinte_pem(cert_pem: &[u8]) -> Result<String> {
    let der = CertificateDer::pem_slice_iter(cert_pem)
        .next()
        .ok_or_else(|| anyhow!("aucun certificat trouvé dans le fichier PEM"))?
        .map_err(|e| anyhow!("certificat PEM illisible : {e:?}"))?;
    Ok(hex::encode(Sha256::digest(der.as_ref())))
}

/// Formate une empreinte pour l'affichage : `AB:CD:EF:…`.
pub fn empreinte_lisible(empreinte: &str) -> String {
    empreinte
        .as_bytes()
        .chunks(2)
        .map(|c| String::from_utf8_lossy(c).to_uppercase())
        .collect::<Vec<_>>()
        .join(":")
}

/// Charge le certificat configuré, ou génère / réutilise un certificat auto-signé
/// stocké dans `<données>/tls/`.
pub fn charger_ou_generer(
    dossier_donnees: &Path,
    cert: Option<&Path>,
    cle: Option<&Path>,
    noms: &[String],
) -> Result<MaterielTls> {
    if let (Some(cert), Some(cle)) = (cert, cle) {
        let cert_pem = std::fs::read(cert)
            .with_context(|| format!("lecture du certificat {}", cert.display()))?;
        let cle_pem =
            std::fs::read(cle).with_context(|| format!("lecture de la clé {}", cle.display()))?;
        let empreinte = empreinte_pem(&cert_pem)?;
        return Ok(MaterielTls {
            cert_pem,
            cle_pem,
            empreinte,
            auto_signe: false,
        });
    }
    let dossier: PathBuf = dossier_donnees.join("tls");
    let chemin_cert = dossier.join("cert.pem");
    let chemin_cle = dossier.join("key.pem");
    if chemin_cert.exists() && chemin_cle.exists() {
        let cert_pem = std::fs::read(&chemin_cert)?;
        let cle_pem = std::fs::read(&chemin_cle)?;
        if let Ok(empreinte) = empreinte_pem(&cert_pem) {
            return Ok(MaterielTls {
                cert_pem,
                cle_pem,
                empreinte,
                auto_signe: true,
            });
        }
        tracing::warn!("certificat existant illisible : régénération");
    }
    std::fs::create_dir_all(&dossier)?;
    let mut sans: Vec<String> = vec!["localhost".into(), "127.0.0.1".into()];
    for n in noms {
        if !sans.contains(n) {
            sans.push(n.clone());
        }
    }
    let certifie = rcgen::generate_simple_self_signed(sans)
        .map_err(|e| anyhow!("génération du certificat : {e}"))?;
    let cert_pem = certifie.cert.pem().into_bytes();
    let cle_pem = certifie.signing_key.serialize_pem().into_bytes();
    std::fs::write(&chemin_cert, &cert_pem)?;
    std::fs::write(&chemin_cle, &cle_pem)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&chemin_cle, std::fs::Permissions::from_mode(0o600));
    }
    let empreinte = hex::encode(Sha256::digest(certifie.cert.der().as_ref()));
    tracing::info!(
        "certificat HTTPS auto-signé généré dans {}",
        dossier.display()
    );
    Ok(MaterielTls {
        cert_pem,
        cle_pem,
        empreinte,
        auto_signe: true,
    })
}
