import { useEffect, useEffectEvent, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { useForm, Controller, useFieldArray } from 'react-hook-form';
import { zodResolver } from '@hookform/resolvers/zod';
import { toast } from 'sonner';
import { blogFormSchema, type BlogFormData } from '@/schemas/blog.schema';
import type { ContentFormat, PostModel } from '@/domains/post';
import type { CategoryModel } from '@/domains/category';
import MultiChipInput, {
  getRandomColor,
} from '../components/inputs/multi-chip-input';
import {
  Info,
  ImagePlus,
  Tag,
  BookOpen,
  Save,
  FileText,
  Sparkles,
  Globe,
  Languages,
  Plus,
  X,
  ChevronDown,
  RotateCw,
} from 'lucide-react';
import ThumbnailsInput from '../components/inputs/thumbnail-input';
import { getApiUrl, authenticatedFetch } from '@/config/api.config';
import { useAuth } from '@/auth/AuthContext';
import { convertArticle } from '../components/inputs/markdown-editor/conversion-loss';
import { ArticleBodyField, type ArticleBody } from './article-body-field';
import { ConversionDialog, type ConvertedBody } from './conversion-dialog';

const AVAILABLE_LANGUAGES = [{ code: 'vi', displayName: 'Vietnamese (vi)' }];

const EMPTY_FORM: BlogFormData = {
  title: '',
  previewContent: '',
  content: '',
  contentFormat: 'markdown',
  thumbnailPaths: [],
  published: false,
  tagNames: [],
  categoryId: '',
  translations: [],
  rowVersion: 0,
};

const toFormData = (post: PostModel): BlogFormData => ({
  title: post.title,
  previewContent: post.previewContent,
  content: post.content,
  contentFormat: post.contentFormat,
  thumbnailPaths: post.thumbnailPaths ?? [],
  published: post.published,
  tagNames: post.tags?.map((tag) => tag.name) ?? [],
  categoryId: post.categoryId,
  translations: post.translations?.map((t) => ({
    id: t.id,
    languageCode: t.languageCode,
    title: t.title,
    previewContent: t.previewContent,
    content: t.content,
    contentFormat: t.contentFormat,
    slug: t.slug,
  })) ?? [],
  rowVersion: post.rowVersion,
});

/** The texts of `data` that are stored as HTML and would be saved as Markdown. */
const findConversions = (data: BlogFormData, stored: PostModel | undefined): ConvertedBody[] => {
  const convertedBody = (name: string, before: ArticleBody | undefined, format: ContentFormat): ConvertedBody[] =>
    before?.contentFormat === 'html' && format === 'markdown' ? [{ name, losses: convertArticle(before.content).losses }] : [];
  const before = replacedTranslations(data, stored);
  return [
    ...convertedBody('Main article', stored, data.contentFormat),
    ...data.translations.flatMap((translation, index) =>
      convertedBody(`Translation (${translation.languageCode})`, before[index], translation.contentFormat)),
  ];
};

const storedTranslation = (stored: PostModel | undefined, id: string | undefined) =>
  stored?.translations?.find((translation) => translation.id === id);

/**
 * The stored translation that each item of `data` saves over, matched as the API does: by `id`,
 * and without one (a language that was removed and added again) by language, ignoring case,
 * among those that no other item claims by `id`, lowest `id` first.
 */
const replacedTranslations = (data: BlogFormData, stored: PostModel | undefined) => {
  const claimedIds = new Set(data.translations.map((translation) => translation.id));
  const unclaimed = (stored?.translations ?? [])
    .filter((translation) => !claimedIds.has(translation.id))
    .sort((a, b) => String(a.id).localeCompare(String(b.id)));
  return data.translations.map(({ id, languageCode }) => id
    ? storedTranslation(stored, id)
    : unclaimed.find((translation) => translation.languageCode.toLowerCase() === languageCode.toLowerCase()));
};

/** Puts the stored HTML back wherever it would be replaced. */
const keepHtml = (data: BlogFormData, stored: PostModel | undefined): BlogFormData => {
  const restore = <T extends ArticleBody>(body: T, before: ArticleBody | undefined): T =>
    before?.contentFormat === 'html' ? { ...body, content: before.content, contentFormat: before.contentFormat } : body;
  const before = replacedTranslations(data, stored);
  return {
    ...restore(data, stored),
    translations: data.translations.map((translation, index) => restore(translation, before[index])),
  };
};

/** The reason that the API gives, for example why it refuses a text. */
const readErrorMessage = async (response: Response): Promise<string> => {
  const fallback = 'Failed to save post';
  try {
    const { errors } = await response.json() as { errors?: string[] };
    return errors?.join(' ') || fallback;
  } catch {
    return fallback;
  }
};

export default function BlogForm({ id }: { id?: string }) {
  const navigate = useNavigate();
  const { token } = useAuth();
  const [categories, setCategories] = useState<CategoryModel[]>([]);
  const [storedPost, setStoredPost] = useState<PostModel>();
  // A new version gives the editors the text that was just loaded.
  const [loadVersion, setLoadVersion] = useState(0);
  const [isSaving, setIsSaving] = useState(false);
  const [uploadingBodies, setUploadingBodies] = useState<readonly string[]>([]);
  const [pendingSave, setPendingSave] = useState<{ data: BlogFormData; conversions: ConvertedBody[] }>();
  const [fetchingData, setFetchingData] = useState(false);
  const [activeTranslationTab, setActiveTranslationTab] = useState(0);
  const [activeMainTab, setActiveMainTab] = useState<'main' | 'translations'>('main');

  // Collapsible states for main content sections
  const [basicInfoOpen, setBasicInfoOpen] = useState(true);
  const [thumbnailsOpen, setThumbnailsOpen] = useState(true);
  const [tagsOpen, setTagsOpen] = useState(true);
  const [previewContentOpen, setPreviewContentOpen] = useState(true);
  const [fullArticleOpen, setFullArticleOpen] = useState(true);
  const [fabOpen, setFabOpen] = useState(false);

  const {
    register,
    handleSubmit,
    control,
    reset,
    watch,
    setValue,
    formState: { errors, isSubmitting, isSubmitted, isDirty },
  } = useForm<BlogFormData>({
    resolver: zodResolver(blogFormSchema),
    defaultValues: EMPTY_FORM,
  });

  const { fields, append, remove } = useFieldArray({
    control,
    name: 'translations',
    // The default, `id`, would hide the id of the translation itself.
    keyName: 'fieldKey',
  });

  const translations = watch('translations');
  const isLoading = isSubmitting || isSaving || fetchingData;
  const isUploading = uploadingBodies.length > 0;

  const reloadPostData = async () => {
    if (!id) return;

    setFetchingData(true);
    try {
      const response = await authenticatedFetch(
        getApiUrl(`/posts/${id}`),
        token,
        { cache: 'no-store' }
      );

      if (response && response.ok) {
        const res: { data: PostModel } = await response.json();
        setStoredPost(res.data);
        setLoadVersion((version) => version + 1);
        reset(toFormData(res.data));
      } else {
        toast.error('Failed to load post data');
      }
    } catch (error) {
      console.error('Error fetching post:', error);
      toast.error('Error loading post');
    } finally {
      setFetchingData(false);
    }
  };

  const loadForm = useEffectEvent(() => {
    if (id) {
      void reloadPostData();
    } else {
      reset(EMPTY_FORM);
      setStoredPost(undefined);
      setLoadVersion((version) => version + 1);
    }
  });

  // Not on every new token: those come while the author writes, and loading would drop the text.
  const hasToken = Boolean(token);
  useEffect(() => {
    loadForm();
  }, [id, hasToken]);

  useEffect(() => {
    const fetchCategories = async () => {
      try {
        const response = await authenticatedFetch(
          getApiUrl('/categories'),
          token,
          { cache: 'no-store' },
        );
        if (response.ok) {
          const res: { data: CategoryModel[] } = await response.json();
          setCategories(res.data);

          const currentCategoryId = watch('categoryId');
          if (!currentCategoryId && res.data.length > 0 && !id) {
            setValue('categoryId', res.data[0].id);
          }
        }
      } catch (error) {
        console.error('Error fetching categories:', error);
        toast.error('Failed to load categories');
        setCategories([]);
      }
    };

    fetchCategories();
  }, [id, token, setValue, watch]);

  const savePost = async (data: BlogFormData) => {
    setIsSaving(true);
    try {
      const postData = {
        id,
        ...data,
        translations: data.translations.map((t) => ({
          id: t.id || undefined,
          languageCode: t.languageCode,
          title: t.title,
          previewContent: t.previewContent,
          content: t.content,
          contentFormat: t.contentFormat,
          slug: t.slug || undefined,
        })),
      };

      const method = id ? 'PUT' : 'POST';

      const response = await authenticatedFetch(
        getApiUrl('/posts'),
        token,
        {
          method,
          headers: {
            'Content-Type': 'application/json',
          },
          body: JSON.stringify(postData),
        },
      );

      if (response.ok) {
        toast.success(id ? 'Post updated successfully' : 'Post created successfully');
        navigate('/admin/blogs');
      } else {
        toast.error(await readErrorMessage(response));
      }
    } catch (error) {
      console.error('Error submitting form:', error);
      toast.error('Network error. Please try again.');
    } finally {
      setIsSaving(false);
    }
  };

  const onSubmit = async (data: BlogFormData) => {
    if (isUploading) {
      toast.error('Wait until the image upload has finished');
      return;
    }
    const conversions = findConversions(data, storedPost);
    if (conversions.length > 0) setPendingSave({ data, conversions });
    else await savePost(data);
  };

  const confirmSave = (data: BlogFormData) => {
    setPendingSave(undefined);
    void savePost(data);
  };

  const setBodyUploading = (key: string, isBodyUploading: boolean) =>
    setUploadingBodies((current) => [...current.filter((other) => other !== key), ...(isBodyUploading ? [key] : [])]);

  const onFormError = (formErrors: typeof errors) => {
    // Collect all error messages
    const errorMessages: string[] = [];

    const extractErrors = (obj: Record<string, unknown>, prefix = '') => {
      for (const [key, value] of Object.entries(obj)) {
        if (value && typeof value === 'object') {
          if ('message' in value && typeof value.message === 'string') {
            const fieldName = prefix ? `${prefix}.${key}` : key;
            errorMessages.push(`${fieldName}: ${value.message}`);
          } else if (Array.isArray(value)) {
            value.forEach((item, index) => {
              if (item && typeof item === 'object') {
                extractErrors(item as Record<string, unknown>, `${key}[${index}]`);
              }
            });
          } else {
            extractErrors(value as Record<string, unknown>, prefix ? `${prefix}.${key}` : key);
          }
        }
      }
    };

    extractErrors(formErrors as Record<string, unknown>);

    if (errorMessages.length > 0) {
      // Show first error as main toast, mention if there are more
      const firstError = errorMessages[0];
      const moreCount = errorMessages.length - 1;
      const message = moreCount > 0
        ? `${firstError} (+${moreCount} more errors)`
        : firstError;
      toast.error(message);
    } else {
      toast.error('Please fix the form errors before submitting');
    }
  };

  const addTranslationTab = () => {
    append({
      id: '',
      languageCode: '',
      title: '',
      previewContent: '',
      content: '',
      contentFormat: 'markdown',
      slug: '',
    });
    setActiveTranslationTab(fields.length);
  };

  const removeTranslationTab = (index: number) => {
    remove(index);
    if (activeTranslationTab >= fields.length - 1) {
      setActiveTranslationTab(Math.max(0, fields.length - 2));
    }
  };

  const isAddTranslationDisabled = () => {
    const usedLanguages = translations?.map((t) => t.languageCode) || [];
    const allUsed = AVAILABLE_LANGUAGES.every((lang) => usedLanguages.includes(lang.code));
    const maxReached = fields.length >= AVAILABLE_LANGUAGES.length;
    return allUsed || maxReached;
  };

  const handleRefreshContent = async () => {
    if (isDirty && !window.confirm('Refreshing content will discard unsaved changes. Continue?')) {
      return;
    }
    await reloadPostData();
  };

  return (
    <form onSubmit={handleSubmit(onSubmit, onFormError)} className="space-y-6 w-full">
      {/* Main Tabs - Modern Segmented Control */}
      <div className="bg-base-200/50 p-1.5 rounded-2xl inline-flex gap-1 shadow-inner">
        <button
          type="button"
          className={`relative px-6 py-3 rounded-xl font-medium text-sm transition-all duration-300 flex items-center gap-2
            ${activeMainTab === 'main'
              ? 'bg-white text-primary shadow-md shadow-primary/10 scale-[1.02]'
              : 'text-base-content/60 hover:text-base-content hover:bg-base-100/50'
            }`}
          onClick={() => setActiveMainTab('main')}
        >
          <div className={`p-1.5 rounded-lg transition-colors duration-300 ${activeMainTab === 'main' ? 'bg-primary/10' : 'bg-transparent'}`}>
            <FileText className={`w-4 h-4 transition-colors duration-300 ${activeMainTab === 'main' ? 'text-primary' : ''}`} />
          </div>
          <span>Main Content</span>
          {activeMainTab === 'main' && (
            <span className="absolute -bottom-1 left-1/2 -translate-x-1/2 w-8 h-1 bg-primary rounded-full" />
          )}
        </button>
        <button
          type="button"
          className={`relative px-6 py-3 rounded-xl font-medium text-sm transition-all duration-300 flex items-center gap-2
            ${activeMainTab === 'translations'
              ? 'bg-white text-neutral shadow-md shadow-neutral/10 scale-[1.02]'
              : 'text-base-content/60 hover:text-base-content hover:bg-base-100/50'
            }`}
          onClick={() => setActiveMainTab('translations')}
        >
          <div className={`p-1.5 rounded-lg transition-colors duration-300 ${activeMainTab === 'translations' ? 'bg-neutral/10' : 'bg-transparent'}`}>
            <Globe className={`w-4 h-4 transition-colors duration-300 ${activeMainTab === 'translations' ? 'text-neutral' : ''}`} />
          </div>
          <span>Translations</span>
          {fields.length > 0 && (
            <span className={`badge badge-sm transition-all duration-300 ${activeMainTab === 'translations' ? 'badge-neutral' : 'badge-ghost'}`}>
              {fields.length}
            </span>
          )}
          {activeMainTab === 'translations' && (
            <span className="absolute -bottom-1 left-1/2 -translate-x-1/2 w-8 h-1 bg-neutral rounded-full" />
          )}
        </button>
      </div>

      {/* Tab Content */}
      <div className="bg-base-100 rounded-2xl border border-base-300 p-6 shadow-sm">
        {/* Main Content Tab */}
        {/* Both tabs stay mounted: an editor that is removed loses its cursor and undo history. */}
          <div className="space-y-4" hidden={activeMainTab !== 'main'}>
            {/* Basic Information - Collapsible */}
            <div className="collapse bg-base-100 border border-base-300 rounded-xl">
              <input
                type="checkbox"
                checked={basicInfoOpen}
                onChange={(e) => setBasicInfoOpen(e.target.checked)}
              />
              <div className="collapse-title font-medium flex items-center gap-3">
                <div className="bg-primary/10 p-2 rounded-lg">
                  <Info className="w-5 h-5 text-primary" />
                </div>
                <span>Basic Information</span>
                <ChevronDown className={`w-4 h-4 ml-auto transition-transform duration-300 ${basicInfoOpen ? 'rotate-180' : ''}`} />
              </div>
              <div className="collapse-content">
                <div className="grid grid-cols-1 md:grid-cols-2 gap-4 pt-2">
                  <label className="form-control w-full md:col-span-2">
                    <div className="label">
                      <span className="label-text font-medium">Title</span>
                    </div>
                    <input
                      type="text"
                      {...register('title')}
                      className={`input input-bordered w-full focus:input-primary ${errors.title ? 'input-error' : ''}`}
                      placeholder="Enter an engaging title"
                      disabled={isLoading}
                    />
                    {errors.title && (
                      <div className="label">
                        <span className="label-text-alt text-error">{errors.title.message}</span>
                      </div>
                    )}
                  </label>

                  <label className="form-control w-full">
                    <div className="label">
                      <span className="label-text font-medium">Category</span>
                    </div>
                    <select
                      {...register('categoryId')}
                      className={`select select-bordered w-full focus:select-primary ${errors.categoryId ? 'select-error' : ''}`}
                      disabled={isLoading || categories.length === 0}
                    >
                      <option value="" disabled>
                        Select a category
                      </option>
                      {categories.map((category) => (
                        <option key={category.id} value={category.id}>
                          {category.displayName}
                        </option>
                      ))}
                    </select>
                    {errors.categoryId && (
                      <div className="label">
                        <span className="label-text-alt text-error">{errors.categoryId.message}</span>
                      </div>
                    )}
                    {categories.length === 0 && (
                      <div className="label">
                        <span className="label-text-alt text-warning">No categories available</span>
                      </div>
                    )}
                  </label>

                  <div className="form-control w-full">
                    <div className="label">
                      <span className="label-text font-medium">Published Status</span>
                    </div>
                    <Controller
                      name="published"
                      control={control}
                      render={({ field }) => (
                        <div
                          className={`flex items-center gap-3 border-2 rounded-xl px-4 h-12 transition-all duration-200 ${
                            field.value ? 'border-success bg-success/5' : 'border-base-300 bg-base-100'
                          }`}
                        >
                          <input
                            type="checkbox"
                            className={`toggle ${field.value ? 'toggle-success' : ''}`}
                            checked={field.value}
                            onChange={field.onChange}
                            disabled={isLoading}
                          />
                          <span
                            className={`font-medium ${field.value ? 'text-success' : 'text-base-content/60'}`}
                          >
                            {field.value ? 'Published' : 'Draft'}
                          </span>
                          {field.value && <Sparkles className="w-4 h-4 text-success ml-auto" />}
                        </div>
                      )}
                    />
                  </div>
                </div>
              </div>
            </div>

            {/* Thumbnails - Collapsible */}
            <div className="collapse bg-base-100 border border-base-300 rounded-xl">
              <input
                type="checkbox"
                checked={thumbnailsOpen}
                onChange={(e) => setThumbnailsOpen(e.target.checked)}
              />
              <div className="collapse-title font-medium flex items-center gap-3">
                <div className="bg-secondary/10 p-2 rounded-lg">
                  <ImagePlus className="w-5 h-5 text-secondary" />
                </div>
                <span>Thumbnails</span>
                <span className="badge badge-secondary badge-outline badge-sm ml-2">Optional</span>
                <ChevronDown className={`w-4 h-4 ml-auto transition-transform duration-300 ${thumbnailsOpen ? 'rotate-180' : ''}`} />
              </div>
              <div className="collapse-content">
                <div className="pt-2">
                  <Controller
                    name="thumbnailPaths"
                    control={control}
                    render={({ field }) => (
                      <ThumbnailsInput
                        value={field.value}
                        onUploadSuccess={(urls) => field.onChange([...urls])}
                      />
                    )}
                  />
                </div>
              </div>
            </div>

            {/* Tags - Collapsible */}
            <div className="collapse bg-base-100 border border-base-300 rounded-xl">
              <input
                type="checkbox"
                checked={tagsOpen}
                onChange={(e) => setTagsOpen(e.target.checked)}
              />
              <div className="collapse-title font-medium flex items-center gap-3">
                <div className="bg-accent/10 p-2 rounded-lg">
                  <Tag className="w-5 h-5 text-accent" />
                </div>
                <span>Tags</span>
                <span className="badge badge-accent badge-outline badge-sm ml-2">Optional</span>
                <ChevronDown className={`w-4 h-4 ml-auto transition-transform duration-300 ${tagsOpen ? 'rotate-180' : ''}`} />
              </div>
              <div className="collapse-content">
                <div className="pt-2">
                  <Controller
                    name="tagNames"
                    control={control}
                    render={({ field }) => (
                      <MultiChipInput
                        chips={field.value.map((tag) => ({
                          label: tag,
                          color: getRandomColor(),
                        }))}
                        setChips={(chips: { label: string; color: string }[]) => {
                          field.onChange(chips.map((chip) => chip.label.toLowerCase()));
                        }}
                        className="flex flex-wrap border-2 border-base-300 rounded-xl p-3 min-h-[52px] bg-base-100 focus-within:border-accent transition-colors"
                        loading={isLoading}
                        formControlName="tags"
                      />
                    )}
                  />
                  <div className="label">
                    <span className="label-text-alt text-base-content/50">Press Enter to add a tag</span>
                  </div>
                </div>
              </div>
            </div>

            {/* Preview Content - Collapsible */}
            <div className="collapse bg-base-100 border border-base-300 rounded-xl">
              <input
                type="checkbox"
                checked={previewContentOpen}
                onChange={(e) => setPreviewContentOpen(e.target.checked)}
              />
              <div className="collapse-title font-medium flex items-center gap-3">
                <div className="bg-info/10 p-2 rounded-lg">
                  <BookOpen className="w-5 h-5 text-info" />
                </div>
                <span>Preview Content</span>
                <ChevronDown className={`w-4 h-4 ml-auto transition-transform duration-300 ${previewContentOpen ? 'rotate-180' : ''}`} />
              </div>
              <div className="collapse-content">
                <div className="pt-2">
                  <textarea
                    {...register('previewContent')}
                    className={`textarea textarea-bordered w-full min-h-28 focus:textarea-info ${errors.previewContent ? 'textarea-error' : ''}`}
                    placeholder="Enter a brief preview of your blog post..."
                    disabled={isLoading}
                  />
                  {errors.previewContent && (
                    <div className="label">
                      <span className="label-text-alt text-error">{errors.previewContent.message}</span>
                    </div>
                  )}
                </div>
              </div>
            </div>

            {/* Full Article Content - Collapsible */}
            <div className="collapse bg-base-100 border border-base-300 rounded-xl">
              <input
                type="checkbox"
                checked={fullArticleOpen}
                onChange={(e) => setFullArticleOpen(e.target.checked)}
              />
              <div className="collapse-title font-medium flex items-center gap-3">
                <div className="bg-warning/10 p-2 rounded-lg">
                  <FileText className="w-5 h-5 text-warning" />
                </div>
                <span>Full Article Content</span>
                <ChevronDown className={`w-4 h-4 ml-auto transition-transform duration-300 ${fullArticleOpen ? 'rotate-180' : ''}`} />
              </div>
              <div className="collapse-content">
                <div className="pt-2">
                  {id && !storedPost ? (
                    <div className="skeleton h-80 w-full" />
                  ) : (
                    <ArticleBodyField
                      key={loadVersion}
                      id="content-editor"
                      label="Full article content"
                      subject="article"
                      stored={storedPost}
                      value={{ content: watch('content'), contentFormat: watch('contentFormat') }}
                      onChange={({ content, contentFormat }) => {
                        setValue('content', content, { shouldDirty: true, shouldValidate: isSubmitted });
                        setValue('contentFormat', contentFormat, { shouldDirty: true });
                      }}
                      onUploadingChange={(isBodyUploading) => setBodyUploading('main', isBodyUploading)}
                      error={errors.content?.message ?? errors.contentFormat?.message}
                    />
                  )}
                </div>
              </div>
            </div>
          </div>

        {/* Translations Tab */}
          <div className="space-y-4" hidden={activeMainTab !== 'translations'}>
            <div className="flex justify-end gap-2">
              {id && (
                <button
                  type="button"
                  className="btn btn-sm btn-ghost gap-1"
                  onClick={handleRefreshContent}
                  disabled={isLoading}
                >
                  <RotateCw className="w-4 h-4" />
                  Refresh content
                </button>
              )}
              <button
                type="button"
                className="btn btn-sm btn-neutral btn-outline gap-1"
                onClick={addTranslationTab}
                disabled={isAddTranslationDisabled() || isLoading}
              >
                <Plus className="w-4 h-4" />
                Add Language
              </button>
            </div>

            {fields.length === 0 ? (
              <div className="text-center py-10 border-2 border-dashed border-base-300 rounded-xl bg-base-200/30">
                <div className="bg-neutral/10 w-16 h-16 rounded-full flex items-center justify-center mx-auto mb-3">
                  <Languages className="w-8 h-8 text-neutral/50" />
                </div>
                <p className="text-base-content/50 text-sm mb-3">No translations added yet</p>
                <button
                  type="button"
                  className="btn btn-sm btn-ghost text-neutral"
                  onClick={addTranslationTab}
                  disabled={isAddTranslationDisabled() || isLoading}
                >
                  <Plus className="w-4 h-4" />
                  Add first translation
                </button>
              </div>
            ) : (
              <>
                {/* Translation Language Tabs */}
                <div className="flex flex-wrap gap-2 mb-4">
                  {fields.map((field, index) => {
                    return (
                      <button
                        key={field.fieldKey}
                        type="button"
                        className={`relative px-4 py-2 rounded-xl font-medium text-sm transition-all duration-300 flex items-center gap-2
                          ${activeTranslationTab === index
                            ? 'bg-neutral text-neutral-content shadow-md shadow-neutral/20'
                            : 'bg-base-200 text-base-content/60 hover:bg-base-300 hover:text-base-content'
                          }`}
                        onClick={() => setActiveTranslationTab(index)}
                      >
                        <Globe className="w-3.5 h-3.5" />
                        <span>{translations[index]?.languageCode?.toUpperCase() || 'New'}</span>
                        {activeTranslationTab === index && (
                          <span className="absolute -bottom-1 left-1/2 -translate-x-1/2 w-6 h-0.5 bg-neutral-content/50 rounded-full" />
                        )}
                      </button>
                    );
                  })}
                </div>

                {/* Translation Content */}
                {fields.map((field, index) => (
                  <div
                    key={field.fieldKey}
                    className={`space-y-4 ${activeTranslationTab === index ? '' : 'hidden'}`}
                  >
                    <div className="flex items-center justify-between p-3 bg-base-200/50 rounded-xl">
                      <span className="text-sm font-medium text-base-content/70 flex items-center gap-2">
                        <Languages className="w-4 h-4" />
                        Translation #{index + 1}
                      </span>
                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          className="btn btn-sm btn-ghost text-error hover:bg-error/10 gap-1"
                          onClick={() => removeTranslationTab(index)}
                          disabled={isLoading}
                        >
                          <X className="w-4 h-4" />
                          Remove
                        </button>
                      </div>
                    </div>

                    {/* Language Selection */}
                    <label className="form-control w-full">
                      <div className="label">
                        <span className="label-text font-medium">Language</span>
                      </div>
                      <select
                        {...register(`translations.${index}.languageCode`)}
                        className={`select select-bordered w-full focus:select-neutral ${
                          errors.translations?.[index]?.languageCode ? 'select-error' : ''
                        }`}
                        disabled={isLoading}
                      >
                        <option value="">Select Language</option>
                        {AVAILABLE_LANGUAGES.map((lang) => (
                          <option key={lang.code} value={lang.code}>
                            {lang.displayName}
                          </option>
                        ))}
                      </select>
                      {errors.translations?.[index]?.languageCode && (
                        <div className="label">
                          <span className="label-text-alt text-error">
                            {errors.translations[index]?.languageCode?.message}
                          </span>
                        </div>
                      )}
                    </label>

                    {/* Translated Title */}
                    <label className="form-control w-full">
                      <div className="label">
                        <span className="label-text font-medium">Translated Title</span>
                      </div>
                      <input
                        type="text"
                        {...register(`translations.${index}.title`)}
                        className={`input input-bordered w-full focus:input-neutral ${
                          errors.translations?.[index]?.title ? 'input-error' : ''
                        }`}
                        placeholder="Enter translated title"
                        disabled={isLoading}
                      />
                      {errors.translations?.[index]?.title && (
                        <div className="label">
                          <span className="label-text-alt text-error">
                            {errors.translations[index]?.title?.message}
                          </span>
                        </div>
                      )}
                    </label>

                    {/* Translated Preview Content */}
                    <label className="form-control w-full">
                      <div className="label">
                        <span className="label-text font-medium">Translated Preview</span>
                      </div>
                      <textarea
                        {...register(`translations.${index}.previewContent`)}
                        className={`textarea textarea-bordered w-full min-h-24 focus:textarea-neutral ${
                          errors.translations?.[index]?.previewContent ? 'textarea-error' : ''
                        }`}
                        placeholder="Enter translated preview content"
                        disabled={isLoading}
                      />
                      {errors.translations?.[index]?.previewContent && (
                        <div className="label">
                          <span className="label-text-alt text-error">
                            {errors.translations[index]?.previewContent?.message}
                          </span>
                        </div>
                      )}
                    </label>

                    {/* Translated Full Content */}
                    <div className="form-control w-full">
                      <div className="label">
                        <span className="label-text font-medium">Translated Full Content</span>
                      </div>
                      <ArticleBodyField
                        key={loadVersion}
                        id={`translation-content-editor-${field.fieldKey}`}
                        label={`Content of translation #${index + 1}`}
                        subject="translation"
                        stored={storedTranslation(storedPost, field.id)}
                        value={translations[index] ?? field}
                        onChange={({ content, contentFormat }) => {
                          setValue(`translations.${index}.content`, content, { shouldDirty: true, shouldValidate: isSubmitted });
                          setValue(`translations.${index}.contentFormat`, contentFormat, { shouldDirty: true });
                        }}
                        onUploadingChange={(isBodyUploading) => setBodyUploading(field.fieldKey, isBodyUploading)}
                        error={errors.translations?.[index]?.content?.message ?? errors.translations?.[index]?.contentFormat?.message}
                      />
                    </div>
                  </div>
                ))}
              </>
            )}
          </div>
      </div>

      {/* Action Buttons - Custom FAB with toggle */}
      <div className="fixed bottom-8 right-8 z-50 flex flex-col items-center gap-3">
        {/* Expandable Buttons */}
        <div className={`flex flex-col items-center gap-3 transition-all duration-300 ${fabOpen ? 'opacity-100 translate-y-0' : 'opacity-0 translate-y-4 pointer-events-none'}`}>
          {/* Cancel Button */}
          <button
            type="button"
            aria-label="Cancel"
            className="btn btn-lg btn-circle shadow-md bg-base-100 hover:bg-base-200"
            onClick={() => {
              navigate('/admin/blogs');
              setFabOpen(false);
            }}
            disabled={isLoading}
          >
            <X className="w-5 h-5" />
          </button>

          {/* Save/Update Button */}
          <button
            type="submit"
            aria-label="Save"
            className="btn btn-lg btn-circle btn-success shadow-md"
            disabled={isLoading || isUploading}
          >
            {isSubmitting || isSaving ? (
              <span className="loading loading-spinner loading-sm"></span>
            ) : (
              <Save className="w-5 h-5" />
            )}
          </button>
        </div>

        {/* Main FAB Trigger */}
        <button
          type="button"
          aria-label="Actions"
          aria-expanded={fabOpen}
          className={`btn btn-lg btn-circle btn-primary shadow-lg transition-transform duration-300 ${fabOpen ? 'rotate-45' : ''}`}
          onClick={() => setFabOpen(!fabOpen)}
        >
          <Plus className="w-5 h-5" />
        </button>
      </div>

      {pendingSave && (
        <ConversionDialog
          bodies={pendingSave.conversions}
          onCancel={() => setPendingSave(undefined)}
          onKeepHtml={() => confirmSave(keepHtml(pendingSave.data, storedPost))}
          onConvert={() => confirmSave(pendingSave.data)}
        />
      )}
    </form>
  );
}
