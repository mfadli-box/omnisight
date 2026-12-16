use jsonwebtoken::{decode, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation};

use crate::{
    application::{Claims, TokenKind},
    domain::Error,
};

const MAX_TOKEN_BYTES: usize = 4096;

pub struct Jwt {
    signing: EncodingKey,
    verification: DecodingKey,
}

impl Jwt {
    pub fn new(signing_key: &[u8]) -> Result<Self, Error> {
        if signing_key.len() < 32 {
            return Err(Error::Internal);
        }
        Ok(Self {
            signing: EncodingKey::from_secret(signing_key),
            verification: DecodingKey::from_secret(signing_key),
        })
    }

    pub fn sign(&self, claims: Claims) -> Result<String, Error> {
        let token = encode(&Header::new(Algorithm::HS256), &claims, &self.signing)
            .map_err(|_| Error::Internal)?;
        if token.len() > MAX_TOKEN_BYTES {
            return Err(Error::Internal);
        }
        Ok(token)
    }

    pub fn decode(&self, token: &str, kind: TokenKind) -> Result<Claims, Error> {
        if token.len() > MAX_TOKEN_BYTES {
            return Err(Error::Denied);
        }
        let mut validation = Validation::new(Algorithm::HS256);
        validation.leeway = 0;
        validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        validation.set_issuer(&["omnisight"]);
        validation.set_audience(&["omnisight-rest"]);
        let data =
            decode::<Claims>(token, &self.verification, &validation).map_err(|_| Error::Denied)?;
        if data.claims.kind != kind {
            return Err(Error::Denied);
        }
        Ok(data.claims)
    }
}
