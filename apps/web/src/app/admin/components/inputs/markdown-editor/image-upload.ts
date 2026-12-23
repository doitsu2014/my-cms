import { createAuthHeaders, getMediaUploadApiUrl } from '@/config/api.config';

/** Uploads one image to the media library and returns its address. */
export const uploadImage = async (file: File, token: string | null): Promise<string> => {
  const body = new FormData();
  body.append('image', file);
  const response = await fetch(getMediaUploadApiUrl(), { method: 'POST', headers: createAuthHeaders(token), body });
  if (!response.ok) throw new Error(`Image upload failed with status ${response.status}`);
  const result = await response.json() as { data?: { url?: string } };
  if (!result.data?.url) throw new Error('Image upload returned no URL');
  return result.data.url;
};

/** The images of a paste or drop. None when it also has text: office programs add a picture of copied text. */
export const imagesOf = (data: DataTransfer | null): File[] => {
  if (!data || data.getData('text/plain')) return [];
  return Array.from(data.files).filter((file) => file.type.startsWith('image/'));
};
