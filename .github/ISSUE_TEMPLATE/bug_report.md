name: Сообщить об ошибке
description: Сообщить о баге в Jesse
title: "[Bug]: "
labels: ["bug"]
body:
  - type: textarea
    id: description
    attributes:
      label: Описание проблемы
      description: Что именно пошло не так?
    validations:
      required: true
  - type: textarea
    id: steps
    attributes:
      label: Шаги для воспроизведения
      placeholder: |
        1. Открыть...
        2. Нажать...
        3. Увидеть ошибку...
    validations:
      required: true
  - type: input
    id: version
    attributes:
      label: Версия Jesse и Windows
      placeholder: "например: Jesse 0.1.0, Windows 11 24H2"
