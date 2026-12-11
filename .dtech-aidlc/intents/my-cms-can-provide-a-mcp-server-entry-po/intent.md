# Intent

## Problem

The requester wants writers and other permitted users to work on My-CMS content from their AI software: “create and edit posts, category, tags, generste image.” An **MCP server entry point is proposed by requester** to enable that workflow; this intent captures the desired outcomes, not its implementation.

The repository documents an authenticated admin application and REST/GraphQL content interfaces, but the reviewed content route registrations expose no MCP entry point. Posts and categories already have protected create/edit operations; tags participate in content workflows. The reviewed application sources contain no image-generation operation. No user interviews, usage baseline, time-saving measurements, or supported AI-client list were supplied.

Sources: [request text](state.json), [architecture and authorization](../../../docs/architecture/software-architecture.md#route-and-authorization-model), [content route registrations](../../../apps/api/domain_posts/src/api/mod.rs), and [category/tag creation](../../../apps/api/domain_posts/src/handlers/category/create/create_handler.rs).

## Who

- Writers who want to create and revise CMS content while working in AI software.
- Other users permitted to perform the relevant operations. Existing protected content routes admit writer and administrator roles; the request's additional “have permission” eligibility remains undefined, not an approved new permission model.
- Content reviewers who need the resulting posts, taxonomy changes, and images to be inspectable in My-CMS.

## Outcome

An authorized user can use compatible AI software to create and edit posts, categories, and tags, and request image generation for their content. Publishing is allowed when the authenticated user has the necessary permission. Generated images are saved to the CMS media library. These publishing and image-persistence outcomes were confirmed by the requester. Successful work is identifiable and inspectable in My-CMS, rather than existing only in the AI conversation. Users can distinguish completed work from rejected or failed operations. Access through AI software does not grant content privileges the user lacks in My-CMS.

## Signals of success

- In an agreed supported AI client, an eligible user creates a post and edits an existing post; inspection in My-CMS confirms the requested content was saved to the intended records.
- The same demonstration creates and edits a category and a tag; inspection confirms the intended taxonomy changes and any requested associations. Standalone tag editing versus editing through content workflows requires clarification below.
- An authenticated user with publishing permission publishes a post from the agreed AI client; inspection confirms its published state. A user lacking publishing permission is denied, and the post remains unpublished.
- A permitted user requests image generation; the resulting image is saved in the CMS media library and can be inspected there.
- Unauthenticated users and authenticated users lacking the required access cannot mutate content or trigger image generation; negative tests confirm rejection without those side effects.
- For a deliberately invalid content request and a failed image-generation request, the AI client reports failure rather than completion, and inspection confirms no unintended content changes.

## Out of scope

Implementation design, transport, endpoint structure, authentication mechanism, provider selection, and rollout decisions are not settled in this plan. Deletion, bulk operations, translation, user administration, and backup/restore are not requested outcomes.

Open questions for product-owner confirmation before design:

- Which AI clients must be supported, and what constitutes a successful connection for each?
- Does eligibility mean the existing writer/administrator roles only, or separately granted permissions? Are permissions different for content editing and image generation?
- Must a human confirm changes, including publishing, before they take effect?
- Must tags be independently created/renamed, or only managed through post/category associations? How should edits affect existing associations?
- Beyond saving generated images to the CMS media library, should they also be attached to a post? Who authorizes provider usage and spending limits?
