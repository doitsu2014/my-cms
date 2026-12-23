import type { CategoryModel } from './category';
import type { TagModel } from './tag';

/** `html` for articles from before the Markdown editor. */
export type ContentFormat = 'html' | 'markdown';

export interface PostModel {
  id: string;
  title: string;
  previewContent: string;
  content: string;
  contentFormat: ContentFormat;
  thumbnailPaths: string[];
  slug: string;
  published: boolean;
  createdBy: string;
  createdAt: string;
  lastModifiedBy: string;
  lastModifiedAt: string;
  categoryId: string;
  categoryDisplayName: string;
  categorySlug: string;
  rowVersion: number;
  tags?: TagModel[];
  translations?: PostTranslationModel[];
}

export interface PostTranslationModel {
  id: string;
  languageCode: string;
  title: string;
  previewContent: string;
  content: string;
  contentFormat: ContentFormat;
  slug: string;
}

export interface PostInFooterModel {
  id: string;
  title: string;
  previewContent: string;
  slug: string;
  category: CategoryModel;
  translations?: PostTranslationModel[];
  createdAt: string;
}
