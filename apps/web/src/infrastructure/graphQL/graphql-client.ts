import { ApolloClient, InMemoryCache, createHttpLink } from '@apollo/client';
import { setContext } from '@apollo/client/link/context';
import { cmsFetch, getCmsAccessToken } from '../../auth/admin-oauth';
import { config } from '../../config/runtime-config';

// HTTP link to my-cms GraphQL API
const httpLink = createHttpLink({
  uri: config().graphqlApiUrl || 'http://localhost:8989/posts/graphql/mutable',
  fetch: cmsFetch,
});

// Auth link to add the CMS access token to requests (cmsFetch refreshes on a 401)
const authLink = setContext(async (_, { headers }) => {
  const token = getCmsAccessToken();
  return {
    headers: {
      ...headers,
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
    },
  };
});

/**
 * Build Apollo GraphQL Client for my-cms backend
 * Configured with the CMS access token (admin OAuth)
 * Backend: https://github.com/doitsu2014/my-cms
 */
export const buildGraphQLClient = () =>
  new ApolloClient({
    link: authLink.concat(httpLink),
    cache: new InMemoryCache(),
    defaultOptions: {
      watchQuery: {
        fetchPolicy: 'cache-and-network',
      },
      query: {
        fetchPolicy: 'network-only',
      },
    },
  });

/**
 * Build GraphQL Client for cache API (optional)
 */
export const buildCacheGraphQLClient = () =>
  new ApolloClient({
    link: authLink.concat(createHttpLink({
      uri: config().graphqlCacheApiUrl || config().graphqlApiUrl || 'http://localhost:8989/posts/graphql/mutable',
      fetch: cmsFetch,
    })),
    cache: new InMemoryCache(),
  });
