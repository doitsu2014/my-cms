import type { CategoryModel } from '@/domains/category';
import type { PostInFooterModel, PostModel } from '@/domains/post';

type GraphQlNode = {
  translations?: { nodes?: Array<Record<string, unknown>> };
  tags?: { nodes?: Array<{ tags?: Record<string, unknown> }> };
  categories?: Record<string, unknown>;
  [key: string]: unknown;
};

export const mapGraphQlModelToCategoryModel = (
  graphqlNode: GraphQlNode | undefined
): CategoryModel | undefined => {
  return graphqlNode
    ? {
        ...graphqlNode,
        translations: graphqlNode.translations?.nodes.map((node) => ({
          id: node.id,
          languageCode: node.languageCode,
          displayName: node.displayName,
          slug: node.slug
        })),
        tags: graphqlNode.tags?.nodes.map((node) => ({
          id: node.tags?.id,
          name: node.tags?.name,
          slug: node.tags?.slug
        }))
      } as CategoryModel
    : undefined;
};

export const mapGraphQlModelToPostModel = (graphqlNode: GraphQlNode | undefined): PostModel | undefined => {
  return graphqlNode
    ? {
        ...graphqlNode,
        categoryDisplayName: graphqlNode.categories?.displayName,
        categorySlug: graphqlNode.categories?.slug,
        translations: graphqlNode.translations?.nodes.map((node) => ({
          id: node.id,
          languageCode: node.languageCode,
          title: node.title,
          previewContent: node.previewContent,
          content: node.content,
          slug: node.slug
        })),
        tags: graphqlNode.tags?.nodes.map((node) => ({
          id: node.tags?.id,
          name: node.tags?.name,
          slug: node.tags?.slug
        }))
      } as PostModel
    : undefined;
};

export const mapGraphQlModelToPostInFooterModel = (
  graphqlNode: GraphQlNode | undefined
): PostInFooterModel | undefined => {
  return graphqlNode
    ? {
        ...graphqlNode,
        category: mapGraphQlModelToCategoryModel(graphqlNode.categories),
        translations: graphqlNode.translations?.nodes.map((node) => ({
          id: node.id,
          languageCode: node.languageCode,
          title: node.title,
          previewContent: node.previewContent,
          content: node.content,
          slug: node.slug
        }))
      } as PostInFooterModel
    : undefined;
};
