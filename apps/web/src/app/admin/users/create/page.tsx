import { Navigate } from 'react-router-dom';

/** Old bookmark: the create form lives in the users list drawer. */
export default function AdminCreateUserPage() {
  return <Navigate to="/admin/users?user=new" replace />;
}
