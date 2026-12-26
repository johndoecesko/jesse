import React, { useEffect, useState } from "react";
import { api } from "../api";
import type { ChatImage, StoredMessage } from "../types";

export const imageSource = (image: ChatImage) => `data:${image.mediaType};base64,${image.data}`;

/** Читает файл из буфера обмена в base64 без префикса data:. */
export const readImage = (file: File) =>
  new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).replace(/^[^,]*,/, ""));
    reader.onerror = () => reject(new Error("Не удалось прочитать изображение."));
    reader.readAsDataURL(file);
  });

const Picture: React.FC<{ image: ChatImage }> = ({ image }) => (
  <img
    src={imageSource(image)}
    alt="Изображение из сообщения"
    width={image.width}
    height={image.height}
    className="h-auto max-h-80 w-auto max-w-full rounded-[6px] border border-[var(--border-subtle)]"
  />
);

const SavedPicture: React.FC<{ id: number }> = ({ id }) => {
  const [image, setImage] = useState<ChatImage | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let stale = false;
    api.getImage(id).then(
      (result) => !stale && setImage(result),
      (err) => !stale && setError(String(err))
    );
    return () => {
      stale = true;
    };
  }, [id]);
  if (error) return <span className="text-xs text-[var(--danger)]">{error}</span>;
  return image && <Picture image={image} />;
};

export const MessageImages: React.FC<{ message: StoredMessage }> = ({ message }) => {
  const pending = message.images ?? [];
  if (pending.length === 0 && message.imageIds.length === 0) return null;
  return (
    <div className="mt-2 flex flex-wrap gap-2 first:mt-0">
      {pending.map((image, index) => (
        <Picture key={index} image={image} />
      ))}
      {message.imageIds.map((id) => (
        <SavedPicture key={id} id={id} />
      ))}
    </div>
  );
};
