//! Понятные сообщения об ошибках ответа модели.

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ErrorView {
    /// Что случилось.
    pub title: String,
    /// Что делать дальше.
    pub hint: Option<String>,
    /// Исходный текст ошибки, если заголовок его не повторяет.
    pub details: Option<String>,
}

/// Код HTTP из текста вида «Ошибка API (500 Internal Server Error): …».
fn http_status(raw: &str) -> Option<u16> {
    let rest = ["Ошибка Anthropic API (", "Ошибка API (", "Ошибка OpenAI : "]
        .iter()
        .find_map(|prefix| raw.strip_prefix(prefix))?;
    let code = rest.get(..3)?.parse().ok()?;
    (100..600).contains(&code).then_some(code)
}

/// `service` — имя профиля, под которым пользователь знает сервис.
pub fn describe(raw: &str, service: &str) -> ErrorView {
    let known = |title: String, hint: &str| ErrorView {
        title,
        hint: Some(hint.into()),
        details: Some(raw.into()),
    };

    if let Some(code) = http_status(raw) {
        return match code {
            401 => known(
                format!("{service}: ключ не принят (401)"),
                "Проверьте API-ключ в настройках профиля.",
            ),
            402 => known(
                format!("{service}: закончились средства (402)"),
                "Пополните счёт сервиса или выберите другую модель.",
            ),
            403 => known(
                format!("{service}: доступ запрещён (403)"),
                "Проверьте, что ключ даёт доступ к этой модели, или выберите другую.",
            ),
            404 => known(
                format!("{service}: модель или адрес не найдены (404)"),
                "Проверьте название модели и Base URL в настройках профиля.",
            ),
            408 | 504 => known(
                format!("{service}: сервис не успел ответить ({code})"),
                "Повторите запрос или выберите другую модель.",
            ),
            413 => known(
                format!("{service}: запрос слишком большой (413)"),
                "Сократите вложения или очистите контекст.",
            ),
            429 => known(
                format!("{service}: превышен лимит запросов (429)"),
                "Подождите немного и повторите или выберите другую модель.",
            ),
            500..=599 => known(
                format!("{service}: ошибка на стороне сервиса ({code})"),
                "Повторите запрос или выберите другую модель.",
            ),
            _ => known(
                format!("{service}: запрос не принят ({code})"),
                "Проверьте модель и параметры профиля. Ответ сервиса есть в подробностях.",
            ),
        };
    }
    if raw.starts_with("Ошибка HTTP-запроса") {
        return known(
            format!("{service}: нет ответа"),
            "Проверьте подключение к сети, Base URL и что сервис запущен. Если модель отвечает долго, увеличьте таймаут в профиле.",
        );
    }
    if raw.starts_with("Ошибка чтения потока") {
        return known(
            format!("{service}: связь прервалась до конца ответа"),
            "Повторите запрос. Если это происходит часто, увеличьте таймаут в профиле.",
        );
    }
    if raw.starts_with("Ошибка OpenAI ") {
        return known(
            format!("{service}: запрос не принят"),
            "Повторите запрос или выберите другую модель. Ответ сервиса есть в подробностях.",
        );
    }

    // Остальные ошибки Jesse составляет сам: первое предложение называет причину.
    match raw.split_once(". ") {
        Some((title, hint)) => ErrorView {
            title: title.into(),
            hint: Some(hint.into()),
            details: None,
        },
        None => ErrorView {
            title: raw.into(),
            hint: None,
            details: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_errors_get_a_reason_and_keep_the_original() {
        let raw =
            r#"Ошибка Anthropic API (500 Internal Server Error): {"error":{"type":"api_error"}}"#;
        let view = describe(raw, "Kraber");
        assert_eq!(view.title, "Kraber: ошибка на стороне сервиса (500)");
        assert!(!view.hint.unwrap().contains('{'));
        assert_eq!(view.details.as_deref(), Some(raw));

        for (raw, part) in [
            ("Ошибка API (401 Unauthorized): no key", "ключ не принят"),
            ("Ошибка API (429 Too Many Requests): ", "превышен лимит"),
            ("Ошибка API (418 I'm a teapot): ", "запрос не принят (418)"),
            (
                "Ошибка OpenAI : 503 Service Unavailable: x",
                "сервиса (503)",
            ),
            ("Ошибка OpenAI invalid_prompt: Bad", "запрос не принят"),
            ("Ошибка HTTP-запроса к LLM: error sending", "нет ответа"),
            ("Ошибка чтения потока: closed", "связь прервалась"),
        ] {
            let view = describe(raw, "Сервис");
            assert!(view.title.contains(part), "{raw}: {}", view.title);
            assert_eq!(view.details.as_deref(), Some(raw));
        }
    }

    #[test]
    fn own_errors_are_split_into_reason_and_advice() {
        let view = describe("Профиль не выбран. Откройте настройки.", "Jesse");
        assert_eq!(view.title, "Профиль не выбран");
        assert_eq!(view.hint.as_deref(), Some("Откройте настройки."));
        assert_eq!(view.details, None);
        assert_eq!(describe("Чат не найден", "Jesse").title, "Чат не найден");
    }
}
