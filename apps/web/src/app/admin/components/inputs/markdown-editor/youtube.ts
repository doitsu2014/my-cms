const VIDEO_ID = /^[\w-]{11}$/;
const PATH_KINDS = ['embed', 'shorts', 'live', 'v'];

export interface YoutubeVideo {
  id: string;
  /** Seconds from the beginning, 0 when there is none. */
  start: number;
}

/** Reads the video from any usual YouTube address, or returns undefined. */
export const parseYoutubeUrl = (address: string): YoutubeVideo | undefined => {
  let url: URL;
  try {
    url = new URL(address.trim(), 'https://invalid.invalid');
  } catch {
    return undefined;
  }
  const host = url.hostname.replace(/^(?:www|m|music)\./, '');
  const path = url.pathname.split('/').filter(Boolean);
  let id: string | null | undefined;
  if (host === 'youtu.be') id = path[0];
  else if (host === 'youtube.com' || host === 'youtube-nocookie.com') {
    id = PATH_KINDS.includes(path[0]) ? path[1] : url.searchParams.get('v');
  }
  if (!id || !VIDEO_ID.test(id)) return undefined;
  return { id, start: parseStart(url.searchParams.get('start') ?? url.searchParams.get('t')) };
};

/** `90`, `90s` or `1m30s`. */
const parseStart = (value: string | null): number => {
  const [, hours, minutes, seconds] = /^(?:(\d+)h)?(?:(\d+)m)?(?:(\d+)s?)?$/.exec(value ?? '') ?? [];
  return Number(hours ?? 0) * 3600 + Number(minutes ?? 0) * 60 + Number(seconds ?? 0);
};

/** The only form of embed that the article renderer keeps. */
export const youtubeEmbedHtml = ({ id, start }: YoutubeVideo): string =>
  `<iframe src="https://www.youtube.com/embed/${id}${start > 0 ? `?start=${start}` : ''}" width="640" height="360" allowfullscreen></iframe>`;
