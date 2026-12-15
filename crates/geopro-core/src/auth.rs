//! Autenticacao PBKDF2-HMAC-SHA256 compativel com contas.json + tokens HMAC de sessao HTTP.

use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use pbkdf2::pbkdf2_hmac;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use subtle::ConstantTimeEq;

pub const ALGORITMO_PADRAO: &str = "PBKDF2-SHA256";
pub const ITERACOES_PADRAO: u32 = 200_000;
pub const SENHA_MINIMA: usize = 8;
pub const PERFIS_VALIDOS: &[&str] = &["Analista", "Administrador"];

type HmacSha256 = Hmac<Sha256>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContaArmazenada {
    pub email: String,
    pub nome: String,
    #[serde(default)]
    pub organizacao: String,
    #[serde(default = "perfil_padrao")]
    pub perfil: String,
    pub sal: String,
    pub hash: String,
}

fn perfil_padrao() -> String {
    "Analista".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContaPublica {
    pub nome: String,
    pub email: String,
    pub organizacao: String,
    pub perfil: String,
}

impl From<&ContaArmazenada> for ContaPublica {
    fn from(c: &ContaArmazenada) -> Self {
        Self {
            nome: c.nome.clone(),
            email: c.email.clone(),
            organizacao: c.organizacao.clone(),
            perfil: c.perfil.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArquivoContas {
    pub algoritmo: String,
    pub iteracoes: u32,
    pub contas: Vec<ContaArmazenada>,
}

impl Default for ArquivoContas {
    fn default() -> Self {
        Self {
            algoritmo: ALGORITMO_PADRAO.to_string(),
            iteracoes: ITERACOES_PADRAO,
            contas: Vec::new(),
        }
    }
}

pub fn derivar_pbkdf2_hex(senha: &str, sal: &[u8], iteracoes: u32) -> String {
    let mut out = [0u8; 32];
    pbkdf2_hmac::<Sha256>(senha.as_bytes(), sal, iteracoes, &mut out);
    hex::encode(out)
}

pub fn carregar_contas(caminho: &Path) -> Result<ArquivoContas> {
    if !caminho.exists() {
        return Ok(ArquivoContas::default());
    }
    let texto = fs::read_to_string(caminho)
        .with_context(|| format!("Falha ao ler arquivo de contas: {}", caminho.display()))?;
    let dados: ArquivoContas = serde_json::from_str(&texto)
        .with_context(|| format!("JSON invalido em {}", caminho.display()))?;
    Ok(dados)
}

pub fn salvar_contas(dados: &mut ArquivoContas, caminho: &Path) -> Result<()> {
    dados.contas.sort_by(|a, b| a.email.cmp(&b.email));
    if let Some(pai) = caminho.parent() {
        fs::create_dir_all(pai)?;
    }
    let mut json = serde_json::to_string_pretty(dados)?;
    json.push('\n');
    fs::write(caminho, json)?;
    Ok(())
}

fn email_valido(email: &str) -> bool {
    let partes: Vec<&str> = email.split('@').collect();
    if partes.len() != 2 || partes[0].is_empty() || partes[1].is_empty() {
        return false;
    }
    partes[1].contains('.') && !email.chars().any(|c| c.is_whitespace())
}

pub fn definir_conta(
    caminho: &Path,
    email: &str,
    senha: &str,
    nome: Option<&str>,
    organizacao: Option<&str>,
    perfil: Option<&str>,
) -> Result<ContaPublica> {
    let email_limpo = email.trim().to_lowercase();
    if !email_valido(&email_limpo) {
        bail!("Informe um endereço de e-mail válido.");
    }
    if senha.chars().count() < SENHA_MINIMA {
        bail!("A senha deve ter pelo menos {SENHA_MINIMA} caracteres.");
    }
    if let Some(p) = perfil {
        if !PERFIS_VALIDOS.contains(&p) {
            bail!("Perfil inválido. Use Analista ou Administrador.");
        }
    }

    let mut dados = carregar_contas(caminho)?;
    let iteracoes = dados.iteracoes.max(10_000);

    let mut sal_bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut sal_bytes);
    let sal_hex = hex::encode(sal_bytes);
    let hash_hex = derivar_pbkdf2_hex(senha, &sal_bytes, iteracoes);

    let publica = if let Some(existente) = dados.contas.iter_mut().find(|c| c.email == email_limpo) {
        if let Some(n) = nome {
            if !n.trim().is_empty() {
                existente.nome = n.trim().to_string();
            }
        }
        if let Some(o) = organizacao {
            existente.organizacao = o.trim().to_string();
        }
        if let Some(p) = perfil {
            existente.perfil = p.to_string();
        }
        existente.sal = sal_hex;
        existente.hash = hash_hex;
        ContaPublica::from(&*existente)
    } else {
        let nome_obrigatorio = nome.map(str::trim).unwrap_or("");
        if nome_obrigatorio.chars().count() < 2 {
            bail!("Informe o nome da pessoa (--nome, mínimo 2 caracteres).");
        }
        let nova = ContaArmazenada {
            email: email_limpo,
            nome: nome_obrigatorio.to_string(),
            organizacao: organizacao.unwrap_or("").trim().to_string(),
            perfil: perfil.unwrap_or("Analista").to_string(),
            sal: sal_hex,
            hash: hash_hex,
        };
        let pub_conta = ContaPublica::from(&nova);
        dados.contas.push(nova);
        pub_conta
    };

    salvar_contas(&mut dados, caminho)?;
    Ok(publica)
}

pub fn remover_conta(caminho: &Path, email: &str) -> Result<bool> {
    let alvo = email.trim().to_lowercase();
    let mut dados = carregar_contas(caminho)?;
    let antes = dados.contas.len();
    dados.contas.retain(|c| c.email != alvo);
    if dados.contas.len() == antes {
        return Ok(false);
    }
    salvar_contas(&mut dados, caminho)?;
    Ok(true)
}

pub fn listar_usuarios(caminho: &Path) -> Result<Vec<ContaPublica>> {
    let dados = carregar_contas(caminho)?;
    Ok(dados.contas.iter().map(ContaPublica::from).collect())
}

pub fn autenticar_usuario(caminho: &Path, email: &str, senha: &str) -> Result<Option<ContaPublica>> {
    let email_limpo = email.trim().to_lowercase();
    if email_limpo.is_empty() || senha.is_empty() {
        return Ok(None);
    }
    let dados = carregar_contas(caminho)?;
    let conta_opt = dados.contas.iter().find(|c| c.email == email_limpo);

    // Deriva sempre, mesmo se o e-mail nao existir, evitando side-channel por tempo.
    let sal_bytes = match conta_opt {
        Some(c) => hex::decode(&c.sal).unwrap_or_else(|_| vec![0u8; 16]),
        None => vec![0u8; 16],
    };
    let calculado = derivar_pbkdf2_hex(senha, &sal_bytes, dados.iteracoes);

    if let Some(conta) = conta_opt {
        let iguais: bool = calculado.as_bytes().ct_eq(conta.hash.as_bytes()).into();
        if iguais {
            return Ok(Some(ContaPublica::from(conta)));
        }
    }
    Ok(None)
}

// ---------------------------------------------------------------------------
// Tokens de sessao HTTP assinados com HMAC-SHA256 (para o servidor Axum)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessaoClaims {
    pub conta: ContaPublica,
    pub exp: u64,
}

pub fn criar_token_sessao(conta: &ContaPublica, segredo: &[u8], duracao_seg: u64) -> Result<String> {
    let agora = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let claims = SessaoClaims {
        conta: conta.clone(),
        exp: agora + duracao_seg,
    };
    let payload_b64 = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims)?);
    let mut mac = HmacSha256::new_from_slice(segredo).expect("HMAC aceita qualquer tamanho de chave");
    mac.update(payload_b64.as_bytes());
    let assinatura_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
    Ok(format!("{payload_b64}.{assinatura_b64}"))
}

pub fn verificar_token_sessao(token: &str, segredo: &[u8]) -> Option<ContaPublica> {
    let (payload_b64, assinatura_b64) = token.split_once('.')?;
    let assinatura_bytes = URL_SAFE_NO_PAD.decode(assinatura_b64).ok()?;

    let mut mac = HmacSha256::new_from_slice(segredo).ok()?;
    mac.update(payload_b64.as_bytes());
    mac.verify_slice(&assinatura_bytes).ok()?;

    let payload_bytes = URL_SAFE_NO_PAD.decode(payload_b64).ok()?;
    let claims: SessaoClaims = serde_json::from_slice(&payload_bytes).ok()?;
    let agora = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
    if claims.exp < agora {
        return None;
    }
    Some(claims.conta)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifica_compatibilidade_pbkdf2_admin() {
        let sal = hex::decode("d698604da066256740c1c10bf900659f").unwrap();
        let h = derivar_pbkdf2_hex("geopro123", &sal, 200_000);
        assert_eq!(
            h,
            "132421d8ee605d91c23cd7dc5ba834efc1f4d6cf14a304811857473635323c92"
        );
    }

    #[test]
    fn token_sessao_ida_e_volta() {
        let conta = ContaPublica {
            nome: "Rafael Drago".into(),
            email: "rafael@geopro.br".into(),
            organizacao: "GeoPro".into(),
            perfil: "Administrador".into(),
        };
        let segredo = b"chave-secreta-teste-geopro";
        let tok = criar_token_sessao(&conta, segredo, 3600).unwrap();
        let lida = verificar_token_sessao(&tok, segredo).unwrap();
        assert_eq!(lida.email, "rafael@geopro.br");
        assert!(verificar_token_sessao(&tok, b"outra-chave").is_none());
    }
}
